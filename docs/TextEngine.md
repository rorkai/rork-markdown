# Text engine

This document designs the text engine that replaces TextKit 2 in the iOS renderer. It is a proposal, and nothing in the repository implements it yet. [AGENTS.md](../AGENTS.md) and [Engineering.md](Engineering.md) still settle TextKit 2, and the first pull request of the migration changes those lines.

It is written for a reader who knows how text engines shape, break and draw text but does not know this repository. Each section states a decision, the alternatives it rejects and why, and the risks it carries with the measurement that will show whether each risk is real. Some decisions wait for numbers from a prototype that runs on a phone. [Open decisions](#open-decisions) lists them, and [Prototype measurements](#prototype-measurements) fills in as the numbers arrive.

## The renderer today

The core in `crates/` parses a streamed reply into blocks and describes each change as a patch, which [PatchFormat.md](PatchFormat.md) specifies. On iOS, the Swift package applies each patch to its own model of the reply. For each block, or for each part of a long block, it builds an attributed string from the block's records and the theme. It lays the string out off the main thread with an `NSTextContentStorage`, an `NSTextLayoutManager` and an `NSTextContainer` of its own. A surface view draws the laid-out lines with Core Graphics into tiles near the visible area, and it implements `UITextInput` and the VoiceOver elements on the geometry that TextKit reports.

## Why the renderer leaves TextKit 2

Four limits of TextKit 2 lead to this design.

- Memory. Each laid-out block keeps its TextKit objects, which hold about 6.2 KB plus 49 bytes for each UTF-16 code unit of its text, as the library estimates from measurements on iOS 26 (2026-12). A 318 KB reply therefore keeps more than 15 MB for its layout alone. The glyphs and positions that drawing needs take a fraction of that, as [Memory](#memory) estimates.
- Control. TextKit decides how lines hold their ink and what geometry costs, and the library works around it. It lays a block out a second time when a fallback font's glyphs reach past the line height, so that scripts such as Burmese do not clip. It asks TextKit for selection rectangles only near the visible area, because a long selection otherwise costs as much as the whole selected text on every update.
- One platform. TextKit exists only on Apple platforms. An Android renderer would need a second engine with its own line breaks, selection geometry and tests, and the two would drift apart.
- Testing. TextKit's results can be observed only in a simulator or on a device, and they change with each iOS release. Layout in the core can be tested in Rust on any machine, with fonts the test chooses.

The price is that the library takes over what TextKit gives for free. That is mainly parity with Apple's text, selection and accessibility, and most of this document is about how to keep them.

## What stays the same

The public `Markdown` view and its styles keep their API. The parser, the block model, streaming and the patch format do not change, and the platform still uses patches for the reply's text, links, custom blocks and accessibility. Glyph images still come from the platform's rasterizer, Core Text on iOS, so a glyph looks the same as it does in TextKit. The web build keeps its text in the DOM.

## Layers

The engine has three layers. Each layer has one owner and hands immutable values to the next.

```text
Markdown text
  |
  v
Core, every platform: parser, block model and streaming        exists today
  |  blocks and their records
  v
Core, iOS and Android: text layout                              new
  |  a display list for each paragraph, and geometry queries
  v
Platform renderer: glyph atlas, GPU drawing, selection and accessibility
```

On the web, the core compiled to WebAssembly provides only the first layer. The browser lays out the text in the DOM, so selection, find in page, screen readers and translation keep working the way the browser provides them. Layout lives in a crate of its own, so the WebAssembly build does not carry it.

### Layout input

The core lays out from its own block model, not from patches, so the patch format does not change. The platform gives it three more things.

The theme is a table of text styles and paragraph styles that the platform resolves from the app's theme, Dynamic Type and the accessibility settings. A text style names a font instance, decorations and a color role. A paragraph style gives the line height, the spacing before and after, the indents, the alignment and the tab stops. The platform sends a new theme when a setting changes, and the core lays out again only if a font or a metric changed. Colors stay on the platform as roles. A change of appearance or contrast therefore recolors without a new layout, as [Engineering.md](Engineering.md#text-layout) requires. Colors that change often without changing layout, such as those of a code highlighter, are ranges of the rendered text that the renderer applies when it draws.

The font provider gives the core font data and fallback choices, as [Fonts](#fonts) describes.

The width is the width in points that the text lays out in.

### Display list

The layout of each paragraph is a display list. A paragraph here means a unit that lays out on its own, which is a paragraph, a heading, a list item's paragraph, a table cell or a group of lines of a code block. Splitting long blocks this way keeps the work for an append proportional to the append, as the renderer's layout units do today.

A display list holds four arrays. Each array is flat and typed, so Swift and Kotlin read it where it lies.

| Array | One entry for each | Fields |
| --- | --- | --- |
| Lines | line | Top, height, baseline, UTF-16 range, base direction, first run |
| Runs | glyph run | Font instance, text style, bidi level, x, advance, first glyph, glyph count, UTF-16 range |
| Glyphs | glyph | Glyph id in 16 bits, x and y offset, UTF-16 offset of its cluster |
| Rectangles | decoration | Kind, color role, frame |

Positions are 32-bit floats in points, relative to the paragraph's origin. The runs of a line are in visual order, so drawing walks the arrays without reordering anything. Rectangles cover underlines, strikethrough, the backgrounds of inline code, quote rules, table rules and task boxes.

A display list never changes once it is built, and it is reference counted. The renderer holds one while it draws, and a newer one replaces it between frames. Two platforms read it, so its format is versioned and specified in a document of its own with a reference reader in Rust, the way the patch format is.

Two alternatives were rejected. Handing out the layout object of the shaping library, such as Parley's `Layout`, would keep clusters, style tables and line items that no renderer reads, and it would tie both renderers to that library's API. Copying the result into Swift arrays would keep the same data twice.

### Geometry queries

Selection, hit testing and accessibility ask the core instead of TextKit. An offset counts UTF-16 code units of the rendered text, the unit that `UITextInput` and Android's text APIs use. The core never returns an offset inside a grapheme cluster.

```rust
fn offset_at(&self, point: Point) -> (Offset, Affinity);
fn caret_rect(&self, offset: Offset, affinity: Affinity) -> Rect;
fn selection_rects(&self, range: Range<Offset>, out: &mut Vec<SelectionRect>);
fn line_rects(&self, range: Range<Offset>, out: &mut Vec<Rect>);
```

The queries read display lists. Each one costs a walk over the lines it touches, never a layout. A selection rectangle carries its writing direction, which `UITextSelectionRect` reports.

### The renderer on iOS

A thin Swift layer draws display lists with Metal, as [Drawing on iOS](#drawing-on-ios) describes. It implements `UITextInput` and the VoiceOver elements on the geometry queries. It keeps today's surface view, which does its work near the visible area and places the code block cards and the app's custom views.

### Android

Android uses the same layout crate with a font provider of its own and a native drawing layer, which this document does not design. The core keeps that layer possible. It calls Apple APIs only through the font provider and an optional Core Text shaper, and the display list and the geometry contain no Apple types.

## Fonts

The platform chooses fonts, and the core shapes with them. The core never lists the system's fonts and never picks a fallback font by rules of its own.

A font instance in the theme is a font file, a face index, a size in points and a value for each variation axis. On iOS, the platform resolves each style to a `CTFont` as it does today and reads the font's file URL and variation values from Core Text. Apple's system font is variable, and Core Text sets its optical size axis from the point size on its own. A shaper that sees only the file would use the default optical size. The instance therefore carries the `opsz` and `wght` values that Core Text applied, and the shaper applies the font's tracking table at the instance's point size.

When the font's character map lacks a character, the core asks the provider for a fallback and gives it the base font, the language and the text from that character on. The iOS provider answers with `CTFontCreateForStringWithLanguage`, which follows the cascade list that TextKit uses, so a fallback picks the font TextKit picks. Core Text chooses for each character, not for each script, because symbols and emoji often need another font than the letters of their script. The core therefore caches each answer by base font, language and character, so the provider runs once for each new character, not once for each run. SkParagraph falls back the same way on Apple platforms.

Font data reaches the core as bytes that the platform keeps alive, which on iOS are the memory-mapped font files. Every thread and every reply shares them.

Parley's font collection, Fontique, was the alternative. On Apple platforms it scans every installed font file when it starts, chooses fallback fonts through lists of its own, and rejects fonts with `hvgl` outlines, so Chinese text falls back to Heiti instead of PingFang (fontique 0.14.0, read 2026-12-15). Its choice for each script misses symbols that Core Text finds, such as U+276F ([linebender/parley#678](https://github.com/linebender/parley/issues/678)), and the face it picks can differ from one process to the next ([linebender/parley#1032](https://github.com/linebender/parley/issues/1032)). Each of these breaks parity with TextKit or adds startup time, and the platform already knows the answers.

The risk is that the values Core Text reports leave out something it applies, such as tracking that does not come from the font's tracking table. The prototype compares every sample's advances and pixels with Core Text's, as [Prototype measurements](#prototype-measurements) lists.

## Shaping

Shaping sits behind a trait, so a platform can bring its own shaper and still share line breaking, bidi and the display list.

```rust
trait Shaper: Send + Sync {
    fn shape(&self, text: &str, run: &ShapeRun, out: &mut ShapedRun);
}
```

A `ShapeRun` is a range of text with one font instance, one script, one bidi level and one language. A `ShapedRun` holds glyph ids, advances, offsets and each glyph's cluster, with flags that mark where the run can break without shaping again.

Two shapers are candidates on iOS, and the prototype's numbers choose between them. Android uses HarfRust either way.

HarfRust, the Rust port of HarfBuzz, shapes in the core on every platform. One shaper means one behavior to test, it runs on any thread without crossing into the platform, and the Rust tests see the glyphs that the phone draws. The risk is parity with Apple's own fonts, which rely on AAT tables, the tracking table and Apple's handling of emoji sequences. Flutter's engine shapes with HarfBuzz on iOS and still differs from native text in letter spacing ([flutter/flutter#150824](https://github.com/flutter/flutter/issues/150824)), and its CJK fallback draws one weight lighter ([flutter/flutter#198286](https://github.com/flutter/flutter/issues/198286)), so the risk is real (read 2026-12-15).

Core Text shapes each run on iOS with a `CTLine` behind the same trait, so it returns the glyphs and positions that TextKit uses by construction. It costs an attributed string and a call into Core Text for each run, a second shaper whose behavior differs on Android, and unsafe code that calls Apple APIs from Rust. When Core Text falls back inside a run, the run reports the fonts that it used, so the display list stays exact. GPUI, a Rust UI framework, shapes each line with Core Text on Apple platforms for the same parity.

Four numbers from the phone decide. They are the pixel matrix of each shaper against TextKit, the number of samples whose fallback font differs, the time to lay out the two benchmark replies, and the binary size each shaper adds. If HarfRust matches TextKit within the drawing baseline on every row of the matrix, it wins, because one shaper serves every platform. If it fails a script that Core Text gets right, Core Text shapes on iOS and the trait keeps HarfRust on Android.

## Line breaking and bidi

The core breaks lines itself. It finds break opportunities with ICU4X's segmenter, which implements UAX #14 with dictionary breaking for Thai, Lao, Khmer and Burmese, and it resolves bidi levels by UAX #9, both through the analysis in Parley's lower layer, parley_engine. Breaking is greedy at the paragraph's width, the way TextKit breaks. A word wider than the line breaks between grapheme clusters. Tab stops come from the paragraph style, as code blocks need, and hyphenation stays off, as it is in the renderer today.

The core reorders each line on its own by rule L2, after rule L1 gives trailing whitespace the paragraph's level. A paragraph takes its direction from its first strong character, as [Engineering.md](Engineering.md#text-correctness) requires, and code stays left to right.

The core shapes each run once and breaks lines on the shaped advances. It shapes again only at a line end that the shaper marked as unsafe to break. That sits between Parley 0.14, which shapes the edges of every line again, and SkParagraph, which never does.

Parley's own layout and line breaker was the alternative. It lays out a whole paragraph on every change, which a long paragraph that streams in cannot afford, and its layout object stays alive after the display list is built. It also gives a tab no width ([linebender/parley#302](https://github.com/linebender/parley/issues/302)), and code blocks need tab stops. The core uses the layers below it, which are the analysis and HarfRust.

The risk is a line that breaks where TextKit would not, most likely in CJK punctuation, in URLs and around emoji. The golden tests compare the range of every line with TextKit's, as [Testing text quality](#testing-text-quality) describes.

## Streaming

Most streamed appends change only the last paragraph. The core keeps that paragraph's lines up to its last one and lays out again from the start of the last line. Greedy breaking makes this exact. A line ends at the last break opportunity before the text overflows the width, so it depends only on the text up to the word that overflowed, which the next line already holds. New text at the end can change only the break opportunities a few characters before it. If one of those sits in an earlier line, the core starts from that line instead. If the paragraph had no strong character before the append, its direction can change, and the core lays out the whole paragraph again.

A block whose kind changes, such as a paragraph that becomes a heading, comes as a new block in the patch and lays out from scratch. A change of width lays out every paragraph again. The platform asks for the paragraphs near the visible area first and for the rest afterwards, spread over the cores. Shaped runs are not kept for this, because they cost more memory than the display lists they produce. Android's text stack keeps a global cache of 5,000 shaped words, so that a new width costs little more than line breaking. This design leaves such a cache out until the prototype shows that laying out again over all cores is too slow. Shaping stays a separate step from breaking, so the cache can come later without changing the display list.

A layout result replaces a paragraph's display list only if it was computed for the newest text, as [Engineering.md](Engineering.md#concurrency) requires. Each display list carries the version of the text it was laid out from.

A property test streams each document of the corpus in random chunks and checks that the display lists after the last chunk equal a layout of the whole text, the way `make fuzz` checks the parser today.

## Threading

The core owns no threads. A layout call is a pure function of the paragraph, the theme, the width and the shared font state, and it runs on any thread. The platform schedules the calls. iOS can then give the paragraphs on screen a higher quality of service than the rest, and Android can use its own executors.

The shared font state holds font data, the shaper's tables for each font and the fallback cache. Layout mostly reads it and takes a lock only to add a font instance or a fallback answer. Scratch buffers for analysis and shaping come from a pool, and each thread holds one set at a time.

The main thread reads display lists, encodes drawing and answers geometry queries. It never shapes text or breaks lines.

A thread pool inside the core, such as Rayon, was the alternative. It would hide priorities from the platform's scheduler, add binary size and serve no purpose on the web.

The risk is contention when many workers start on a reply full of a script that no font instance covers yet, so that all of them wait on fallback lookups. The prototype compares layout on one core with layout on all cores for the CJK and mixed-script samples.

## Memory

A paragraph keeps only its display list. Analysis results, shaped runs and the shaper's buffers are scratch and return to the pool after each layout. A glyph takes 14 bytes in the display list, and a run or a line adds a few dozen bytes. Latin text has about one glyph for each UTF-16 code unit, so the target is at most a third of TextKit's 49 bytes for each code unit, which the prototype measures.

Font files are memory-mapped. They take address space but little resident memory beyond the pages in use, and Core Text maps the same files to rasterize.

Freeing a reply drops its display lists, which are a few arrays for each paragraph, so it costs far less than releasing TextKit's objects. The platform still drops them off the main thread, as it does today.

The risk is overhead for each paragraph in replies with many short ones. The prototype measures the total for both benchmark replies.

## Drawing on iOS

Metal draws the text from a glyph atlas. Core Text rasterizes each glyph into the atlas the first time it is drawn, at the screen's scale and at the subpixel positions that Core Text itself distinguishes, in gray for outline glyphs and in color for emoji. A surface draws its visible part every frame through one `CAMetalLayer` the size of that part, and decorations draw as rectangles in the same pass. Every surface shares one atlas, which has a bounded size and evicts the pages it used least recently.

Glyph bitmaps from Core Text keep the glyphs' look. The cost of scrolling moves from rasterizing tiles with Core Graphics to encoding a few thousand quads a frame. The risk is that a glyph composited by the GPU differs from one that Core Graphics draws in place, in blending or in subpixel position. The prototype measures that difference on its own by drawing TextKit's own glyph runs with Metal, and the result is the baseline for every other pixel comparison.

Drawing display lists into tiles with Core Graphics, as the renderer does today, was the alternative. It keeps rasterization exact, but it keeps the main-thread cost of drawing tiles during fast scrolling.

The risk is dropped frames while the reader scrolls fast or holds a selection. The benchmark app's frame meter measures them on the phone.

## Selection, hit testing and accessibility

The surface keeps its `UITextInput` conformance and the system's selection interaction, so the reader gets the same handles, loupe and edit menu. Only the source of geometry changes. Positions, caret rectangles and selection rectangles come from the core's queries instead of TextKit. Word, sentence and paragraph boundaries for the selection gestures still come from the platform's tokenizer over the rendered text.

VoiceOver reads each unit of a reply as one element, with headings marked as headers and links that can be activated, as it does today. The frames of the elements and of their links come from the geometry queries.

The risk is behavior that TextKit gave for free and no test covers, such as where the caret goes at a boundary between directions. The selection tests run against both engines during the migration, and a VoiceOver check on the phone gates the switch of the default.

## Blocks that are not plain text

A code block lays out without wrapping, in groups of lines, so a long block that streams lays out only its last group. A table asks the core for the narrowest and widest layout of each cell, chooses the column widths from them and lays out each cell as a paragraph. Images and the app's own views for code blocks appear in the display list as boxes whose size the platform supplies. The core lays out around them, and the platform places its views over them.

## Embedding in a host

An app that shows many documents in one scroll view, such as a chat transcript, may want to own that scroll view and draw the text of every visible document into one Metal layer pinned to the visible area, using cells only for rows that are not text. The `Markdown` view cannot serve that host. Each view owns its surface and its selection, so a selection cannot cross from one message into the next, and many visible messages mean many layers. The library therefore offers a lower-level API beside the view. The `Markdown` view and its surface are built on the same API, so it is not a second renderer.

The API has three parts, sketched here in Swift.

A document holds one Markdown text and its layout.

```swift
public final class MarkdownDocument: Sendable {
    public init(style: MarkdownStyle, width: CGFloat)
    public func append(_ text: String)
    public func replace(with text: String)
    public func setWidth(_ width: CGFloat)
    public func layOut() async
    @MainActor public var height: CGFloat { get }
    @MainActor public var onLayoutChange: ((MarkdownLayoutChange) -> Void)?
    @MainActor public func discardLayout()
}

public struct MarkdownLayoutChange: Sendable {
    public var oldHeight: CGFloat
    public var newHeight: CGFloat
    public var unchangedHeight: CGFloat
}
```

`MarkdownStyle` is a new public value that carries what the `Markdown` view's modifiers set through the environment today, so a host written in UIKit can style its documents. Layout runs off the main thread. Its result commits on the main actor, and `onLayoutChange` reports it in the same run-loop turn as the commit, before the next frame can draw the new lines. A host that applies the new height inside the callback therefore never shows a document at a height other than its content's. `unchangedHeight` is the height of the top part whose lines did not move, so a host can keep the reader's place inside a document many screens tall. A change computed for an older text never commits over a newer one. `discardLayout()` drops the display lists of a document far from the visible area and keeps its height, so the host's positions stay stable. The next draw or `layOut()` builds the lists again.

A renderer draws parts of many documents into the host's Metal layer.

```swift
@MainActor
public final class MarkdownRenderer {
    public init(device: any MTLDevice)
    public func beginFrame(scale: CGFloat, traits: UITraitCollection) -> MarkdownFrame
}

@MainActor
public struct MarkdownFrame {
    public mutating func draw(_ document: MarkdownDocument, part: CGRect, at origin: CGPoint)
    public func encode(into encoder: any MTLRenderCommandEncoder)
}
```

The host begins a frame, adds the visible part of each visible document at its origin in the layer, and encodes the frame into its own render pass. The frame batches the glyphs of every document into one draw for each atlas page. All renderers on a device share one atlas for each screen scale, so documents never rasterize the same glyph twice. Colors resolve from the traits given to the frame. The host owns the layer, the drawable, the command buffer and when it presents, so it can sync the layer with its scrolling.

Geometry answers in the document's own coordinates.

```swift
extension MarkdownDocument {
    @MainActor public func position(closestTo point: CGPoint) -> MarkdownTextPosition
    @MainActor public func caretRect(for position: MarkdownTextPosition) -> CGRect
    @MainActor public func selectionRects(for range: Range<MarkdownTextPosition>) -> [MarkdownSelectionRect]
    @MainActor public func text(in range: Range<MarkdownTextPosition>) -> String
    @MainActor public func link(at point: CGPoint) -> String?
    @MainActor public func accessibilityElements(in container: Any, origin: CGPoint) -> [UIAccessibilityElement]
    @MainActor public var startPosition: MarkdownTextPosition { get }
    @MainActor public var endPosition: MarkdownTextPosition { get }
}
```

A `MarkdownTextPosition` is a UTF-16 offset in the document's rendered text with an affinity, and it never falls inside a grapheme cluster. A selection that spans documents belongs to the host. The host's `UITextInput` orders positions first by document and then by offset. It asks each document for the rectangles and the text of its part, from the selection's start to the document's end, from start to end, or from the start to the selection's end. Word and sentence boundaries come from the platform's tokenizer over the host's text, as they do for the surface today.

Three alternatives were rejected. One `Markdown` view in each cell keeps the host simple, but each view owns a layer and a selection. A selection then cannot cross messages, and a screen of short messages costs a layer and a render pass for each.

Publishing the display list and letting the host draw it would hand the host the atlas, the subpixel rules and the decorations. Every host would repeat that work, and the pixel tests in this repository would no longer cover what the reader sees.

The library could also implement `UITextInput` over an ordered list of documents. But the host's selection crosses rows that are not Markdown, such as tool steps, so the host owns the order and the text anyway. The library gives it positions and geometry that keep its own `UITextInput` small.

The risk is that a host's frame calls into many documents. The renderer's own work in a frame is measured with ten visible documents in the benchmark app, and the budget is the host's, a share of the 8.3 ms frame.

## Dependencies, size and safety

The layout crate gives the core its first dependencies. They are parley_engine, HarfRust, read-fonts and ICU4X's segmenter and properties, with their own dependencies, about 50 crates in all. Their licenses are Apache 2.0, MIT and the Unicode License, which fit the library's. None needs a C compiler. Each arrives in a pull request of its own with its size and build time, as [Engineering.md](Engineering.md#dependencies) requires.

The core's size budget is 800 KB today, and the layout crate needs a budget of its own, which the prototype's binary size sets. The largest part is probably the dictionary data for the Southeast Asian scripts. If it costs too much, those scripts can take their break opportunities from the platform, at the cost of a second source of breaks.

The layout crate forbids unsafe code, like every crate except the FFI crate. If Core Text shapes on iOS, its calls live in the FFI crate or in a platform crate that the safety rule then names, and each `unsafe` block states its invariant.

## Testing text quality

Three kinds of tests check the text.

Rust tests check the invariants of layout on any machine. Lines cover the text without gaps or overlaps, no range splits a grapheme cluster, a streamed layout equals a whole one, every caret offset hits back to itself, and layout time grows linearly with the text. The fuzz target streams random replies through layout as well as through the parser.

Golden tests compare with TextKit on the CI simulator. For each sample in a corpus that covers the scripts and styles of [Engineering.md](Engineering.md#text-correctness) at two text sizes and in both appearances, the test lays the text out with both engines. It compares the range of every line, and then the pixels against thresholds set from the drawing baseline. The test keeps TextKit as its reference after the library stops using it. The comparison then always runs against the TextKit of the runner's iOS version, and no reference image goes stale when iOS changes. A failing test uploads its images with the result bundle.

A run of the same matrix on a phone gates each step of the migration, because a simulator draws with the Mac's GPU and does not show a phone's frame times.

## Migration

The new renderer arrives in five steps. Each step is its own pull request and leaves the library releasable.

1. The layout crate, its display list format, its geometry queries and the iOS font provider land with their Rust tests and the golden tests. The library does not use them yet.
2. The Metal renderer, selection and accessibility on the core's geometry land behind a switch at the package level, which the demo app, the benchmark app and the tests turn on. Apps cannot turn it on, so the public API does not change. The embedding API lands with it as SPI, so a host can build on it before it is stable.
3. The new renderer becomes the default when the matrix passes on the phone, when the benchmark shows it within the budgets of [Engineering.md](Engineering.md#performance) and no slower or larger than TextKit, and when each accessibility setting that Engineering.md lists works with it.
4. One release ships with the new renderer as the default and TextKit behind the switch, so a regression can be undone with a one-line change.
5. TextKit leaves the library, and the golden tests keep it as their reference.

## Risks

| Risk | Measurement | Bar |
| --- | --- | --- |
| Glyphs or fallback fonts differ from TextKit | Pixel matrix and fallback fonts for each sample, against TextKit | Within the drawing baseline, and no fallback font that differs |
| Lines break in other places | Range of every line in the corpus at three widths and two sizes | Identical, or each difference listed with its reason |
| Layout is slower than TextKit | 350 KB reply and tables reply on one core and on all cores, on the phone | No slower than TextKit on one core |
| An append costs more as the paragraph grows | Layout time for each append while a long paragraph streams | Grows with the append, not the paragraph |
| Frames drop while scrolling | Frame meter during fast scrolling with and without a held selection | No frame over 8.3 ms |
| Layout holds more memory than planned | Bytes held by both laid-out benchmark replies | At most a third of TextKit's |
| The binary grows too much | Size added to a stripped arm64 app | The budget that step 1 sets |
| Selection or VoiceOver regresses | Selection tests on both engines and a VoiceOver check on the phone | Same results as TextKit |
| Font setup slows the first layout | Time from the first call to the first display list after launch | To be set from the prototype |

## Alternatives to a new engine

Keeping TextKit 2 and working around its limits further leaves the memory floor of its objects, the workarounds above and a second engine for Android.

Laying out with Core Text in Swift, with `CTTypesetter` and our own line placement, gives exact parity with less memory than TextKit. It still runs only on Apple platforms, so Android would need its own engine and both would need their own selection geometry and tests. This design keeps the parity in reach a different way, by letting Core Text shape behind the core's trait.

Using each platform's engine, TextKit on iOS and the text layout of Android's framework, gives each platform native text but two sets of line breaks and geometry to keep equal.

Engines written in C++, such as Skia's SkParagraph, would break the repository's rule against C and C++ and bring a large binary.

Parley's whole stack, with its font collection and its layout object, comes closest. This design uses its lower layers and replaces the two parts that conflict with the goals, the font collection for parity and the layout object for memory and streaming, as the sections above explain. cosmic-text was rejected for the same font reason. It searches fixed lists of font families for fallback and has no list for iOS, and its fonts and caches sit in one object that only one thread uses at a time.

## Open decisions

| Decision | What settles it |
| --- | --- |
| Shaper on iOS, HarfRust or Core Text | Pixel matrix, fallback differences, layout time and binary size for each |
| Break data for Thai, Lao, Khmer and Burmese, in the binary or from the platform | Binary size of the dictionaries |
| Whether a new width needs a cache of shaped words | Layout time of the 350 KB reply on all cores |
| Size budget for the layout crate | Binary size of the prototype |

## Prototype measurements

The prototype lays out the benchmark replies in the core and draws them with Metal on an iPhone 17 Pro, against TextKit on the same build of `main`. The cells fill in as the runs finish.

| Measurement | TextKit 2 | HarfRust | Core Text |
| --- | --- | --- | --- |
| 350 KB reply, layout on one core | pending | pending | pending |
| 350 KB reply, layout on all cores | pending | pending | pending |
| Tables reply, layout on one core | pending | pending | pending |
| Tables reply, layout on all cores | pending | pending | pending |
| Memory held by the laid-out 350 KB reply | pending | pending | pending |
| Time to free it | pending | pending | pending |
| Matrix cells within the drawing baseline, of 36 | reference | pending | pending |
| Samples whose fallback font differs from TextKit | reference | pending | pending |
| Binary size added to a stripped app | reference | pending | pending |
| Font setup before the first layout | none | pending | pending |

The matrix covers Latin, bold and italic, code, Arabic, Hebrew, CJK, Thai, Burmese and emoji, at the default and the largest text size, in light and dark.
