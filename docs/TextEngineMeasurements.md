# Text engine measurements

This document holds the measurements for the design in [TextEngine.md](TextEngine.md). It sets the budgets before anything is measured, lists each risk with the measurement that shows it and its bar, and records the numbers measured so far. The design links to the numbers here instead of repeating them. Every number from a phone comes from an iPhone 17 Pro at 120 Hz. A comparison with today's renderer means `main` at the time of the measurement, and each result names the commit of `main` it was measured on.

## Budgets

These budgets are set before the prototype runs, so that the numbers judge the design instead of the design setting its own bar. If a measurement misses a budget, the design changes.

| Budget | Bar |
| --- | --- |
| Binary size that the layout crate and its dependencies add to a stripped arm64 app | At most 2 MB, on top of the parser's 800 KB |
| Memory that a laid-out reply keeps, by the library's estimate | At most 9.9 MB for the 318 KB reply that `scroll-long` shows, a third of the last estimate for TextKit's layouts of it. For the tables reply and a CJK reply, at most what the core kept in the release before, because no run measured TextKit's layouts of either. [Memory of a laid-out reply](#memory-of-a-laid-out-reply) has the runs. |
| Process footprint while the 318 KB reply scrolls | At most `main` on the same run plus 40 MB, judged by five alternating pairs against `main` before Metal becomes the only renderer at step 7 of the [migration](TextEngine.md#migration). Steps 3 and 4 ship behind the runtime switch, so the bar does not gate them. In preliminary pairs on the phone, the Metal layer of `main` at 2b84d66 ended 83.6 MB above `main`'s tiles, and 61.7 MB above them once the layer shrank to 370 by 1,311 points (2026-12-16). Both miss the bar. Strips replaced the layer, and in five pairs they ended 36.2 MB above the tiles and peaked 43.0 MB above them (2026-12-17). Both arms of these runs still hold TextKit's layouts, which the Metal arm keeps until step 5. The bar includes the 25.7 to 26.1 MB that the GPU driver keeps for a process that draws with Metal. [Footprint on the phone](#footprint-on-the-phone) and [Strips on the phone](#strips-on-the-phone) have the runs and the parts of the footprint. |
| Process footprint with several long replies open | At most `main` on the same run. The drawables and the atlas do not grow with the number of open documents. |
| One append to an open paragraph of 6,225 characters, the longest one in 31,482 public replies, laid out whole | At most 20 ms on the phone, a quarter of the 80 ms between appends. [Streaming](TextEngine.md#streaming) says why an append lays out the whole paragraph. |
| Main-thread time of the renderer in a frame with ten visible documents | At most 0.5 ms at the median for encoding. At most 2 ms at the 99th percentile for the whole `display()`, which includes the wait for a drawable, atlas copies and rasterizing after eviction. |
| Frames during a 15-second fast scroll through the 318 KB reply and through the 200-message conversation, with and without a held selection | No frame presented later than one refresh interval after the previous one, at the median of five runs. A miss is recorded here, and the bar stays. |
| Text against a UIKit view beside it | 0 frames apart |
| Time to the first text of a reply, end to end | No later than today's renderer |
| Font setup, as the first layout after launch minus the same layout repeated | At most 2 ms |
| Gray atlas | 4 MB, in pages of 512 by 512 pixels. The atlas stays above it only with pages that a strip drew from in the last 120 strips or that a strip in flight samples. |
| Color atlas | 8 MB, in pages of 512 by 512 pixels, above which the gray atlas's rule applies. The [measurement](#atlas-page-age) sets the age. |
| Layout of a reply on one core | For the whole of `mixed` and of `table-1000`, no slower than the core in the release before, timed with `core-layout` in both builds by turns on the same device. The bar was TextKit's time until the library dropped its TextKit layout, and [the core met it on a simulator](#layout-against-textkit) (2026-12-25). |

## Risks

| Risk | Measurement | Bar |
| --- | --- | --- |
| Glyph advances differ from Core Text | Advance and position of each glyph from each shaper, for every sample at every Dynamic Type size | Each advance within 0.01 pt, and the drift at a line's end within a quarter of a device pixel, or the font is listed for the Core Text shaper |
| Glyphs or fallback fonts differ from TextKit | The [pixel matrix](#pixel-matrix), and the font of every cluster in the corpus, which holds Hangul followed by Han and by 、, and different fallback scripts and emoji next to each other in each order | Within the matrix's tolerances, and no fallback font that differs |
| A theme or fallback font yields no tables | `CTFontCopyTable` for every theme font and every fallback font the corpus reaches, on the phone | Every font yields its tables |
| Lines break in other places | Range of every line in the corpus, at every width from 200 to 500 pt in steps of 1 pt and at every Dynamic Type size | Identical, or an [accepted difference](#accepted-line-differences) |
| Carets differ | Every caret position of the right-to-left and mixed samples against TextKit's | Equivalent positions, as TextEngine.md defines them |
| Streaming costs grow with the paragraph | The lengths of the paragraphs, list items and quotes in public replies, and the time to lay out the longest one whole | The append budget |
| A full layout never commits while text streams | A full layout of the 318 KB reply after a width change while its last paragraph streams | It commits, in at most twice the time of the same layout without the stream |
| Layout gets slower | The 318 KB reply and the table of 1,000 rows on one core | The layout budget |
| Workers wait on each other | Throughput, and the time workers spend waiting, each on its own, for 1,000 independent paragraphs of CJK and mixed text on one core and on all cores | All cores at least twice the throughput of one |
| Frames drop while scrolling | Presented frames, counted against the display's refresh interval, during the scrolls of the scrolling budget on the phone | The scrolling budget |
| Text and views move apart | A capture of the phone's screen over USB against a UIKit sibling, during each motion that [Staying in step with UIKit](TextEngine.md#staying-in-step-with-uikit) lists, with presented times. A row that was already drawn and lacks its Metal marker counts as apart. A high-speed camera that films every refresh confirms a result of 0. | The budget for text against a UIKit view |
| Presenting with the transaction costs the main thread | Time that `display()` waits for the command buffer to be scheduled | Within the renderer's main-thread budget |
| A host's frame costs too much | Main-thread time of the renderer with ten visible documents in the benchmark app | The renderer's main-thread budget |
| Layers come and go while scrolling | Layers created during a scroll through the conversation, and the main-thread time that each creation takes | None created once the pool is warm |
| The atlas thrashes | Evictions each second and render time during a scroll through the conversation at the largest text size, with CJK and emoji | No eviction within a single frame's working set |
| The atlas outgrows its bound | Peak atlas residency during a cold scroll through the conversation, with every frame in flight counted | The atlas budgets |
| Glyphs come out wrong after eviction | The atlas tests in TextEngine.md, including a document revisited unchanged after its pages were reused, with captured pixels | No wrong glyph |
| Drawables reallocate or add up | Changes of drawable size while a reply scrolls, and the peak drawable area of all layers that hold drawables, margins included, in the `Markdown` view and in a host | No change while scrolling inside a reply, and a peak near three times the viewport and its margin |
| The first text is late | Time from opening each benchmark reply to its first text, a CJK reply at the largest text size, a cold open, and a fast scroll into a discarded document that holds one very long paragraph of mixed-direction text | The time to first text budget |
| Glyphs rasterize on the main thread | Glyphs rasterized and time spent on the main thread during the first open of each benchmark reply | None outside eviction and the first screen, whose glyphs rasterize across cores |
| Shaders delay the first frame | Time to compile the shaders and build the pipelines on a cold launch | Off the main thread, with the Core Graphics path drawing until the renderer reports that it is ready |
| Layout holds more memory than planned | The library's estimate for the laid-out 318 KB reply, the tables reply and a CJK reply | The memory budget |
| The process grows | Footprint while the 318 KB reply scrolls and with several long replies open, with each part of the [footprint](#footprint) on its own | The footprint budgets |
| The binary grows too much | Size added to a stripped arm64 app | The binary size budget |
| Font setup slows the first layout | The first layout after launch minus the same layout repeated | The font setup budget |
| Selection or VoiceOver regresses | `CoreDrawingTests` and `CoreDisplayListTests` compare carets, hit tests and selections with TextKit 2. `SpokenUnitTests` and `TableElementTests` check what VoiceOver reads and that its elements stay while text streams. No test runs VoiceOver itself, so a person checks it on the phone while text streams, off the screen and with each accessibility setting. | Every test passes, and VoiceOver keeps its place and reads all text |

### Footprint

The footprint measurements report these parts on their own.

- The drawables.
- The atlas and the vertex buffers.
- The tiles that still draw.
- The laid-out text, which is TextKit's layouts and, from step 3, the core's, each on its own.
- The Metal device and its pipelines, and the memory that the GPU driver keeps for the process.
- Font tables, the shaping state of each font and the fallback cache.
- The rest of the process.

The prototype also breaks down the 67 MB that Metal took over synchronous tiles in the [drawing prototype](#drawing-prototype) the same way.

## Pixel matrix

The matrix covers the 16 samples of the text-correctness corpus in `ios/RorkMarkdownTests/Fixtures/TextCorrectness.json`, which include mixed direction, stacked marks and every script that [Engineering.md](Engineering.md#text-correctness) names. It adds bold and italic, code, and an underlined sample with descenders. Each sample runs at the default and the largest text size, in light and dark.

Both images are drawn at the device's scale in the same color space and compared in 8-bit channels. A pixel differs when any channel differs by more than 2 levels. The share of differing pixels counts the pixels inside the ink bounds of the sample's lines, not the whole image. A localized error fails a cell whatever the share. It is a connected region of more than 4 pixels that each differ by more than 64 levels, which a missing or misplaced glyph leaves and anti-aliasing does not.

A cell passes when its line ranges are identical to TextKit's or differ only by accepted differences, no glyph is missing, no ink is clipped, and the ink bounds of each line are within one device pixel of TextKit's. Its share of differing pixels may be no more than the [drawing baseline](#drawing-baseline) of the same sample. The bold, italic and code rows of the baseline are not yet explained, so they serve as no tolerance until they are explained or brought to zero. Until then those cells use the baseline of the regular sample of the same script.

### Accepted line differences

A line range that differs from TextKit's is accepted only when its cause is known and following TextKit would mean guessing at behavior that Apple does not document. A maintainer accepts it in review of the pull request that adds it, with its cause, to the list of accepted differences that the golden tests read. An accepted difference passes both gates, the line test and the pixel matrix, so it does not hold back the migration. Every other difference fails both.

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

The emoji differ because the prototype placed color glyphs in quarter-pixel bins, while Core Graphics rounds a color glyph's image to the nearest pixel. A rasterizer that places glyphs the way the [checks](#checks) record matched Core Text exactly for emoji. Against TextKit's drawing, emoji matched only once the renderer drew them from each line's origin, as the next section records.

### Drawing from the layout

The Metal renderer drew the glyph runs, backgrounds and quote rules that each block's layout gives for every sample of the layout tests, and the result was compared with TextKit's drawing of the block at scales of 2 and 3. No pixel of any sample differed by more than two levels (iOS 27.2 simulator, 2026-12-20).

Emoji first differed in 0.36% of the ink of a heading to 57.9% of a quote's, by up to 188 levels. TextKit draws each line from its origin on the baseline, and Core Graphics moves an emoji's image to whole pixels from that origin, so the image keeps the origin's fraction of a pixel, is resampled and covers one more row than a bitmap placed on the grid. TextKit also draws emoji opaque in a quote, whose text color has an alpha of 0.6. Since the renderer draws color glyphs from their line's origin and opaque, the emoji samples match in every pixel at a scale of 2 (iOS 27.2 simulator, 2026-12-19).

Mixed direction, Persian, Devanagari and Arabic differed in up to 2.53% of their ink, and the demo's right-to-left reply differed from its tiles by up to 63 levels. The renderer blended each glyph of a run over the ones before it, while Core Graphics merged the overlapping glyphs of a run in the fonts of those samples, as the [checks](#checks) record. Since the renderer merges them in the fonts that Core Graphics merges them in, those samples match as well (iOS 27.2 simulator, 2026-12-20).

At a scale of 2, `GlyphRenderer.draw` drew the runs and rectangles of every sample that draws from runs within two levels of TextKit's drawing in each pixel (iOS 27.2 simulator, 2026-12-16).

At a scale of 3, `render(in:)` of one surface whose text the Metal layer draws differed in no pixel by more than two levels from the same surface drawn in tiles. The surface held a paragraph, a quote with inline code and a short list (iOS 27.2 simulator, 2026-12-16).

## Checks

These facts were checked before the prototype, and the design relies on them. A font matrix, as `CTFontGetMatrix` gives it, maps a point (x, y) of a glyph to (a × x + c × y, b × x + d × y). So a widens the glyphs, c slants them and d stretches them vertically.

| Check | Result |
| --- | --- |
| HarfRust's advances against Core Text's for the system font, on iOS simulators (2026-12-15) | Exact from 11 to 17 pt and at 28 and 40 pt, within 0.12 font units a glyph from 19 to 23 pt, and exactly one font unit wider for every glyph at 33, 34, 47 and 53 pt. Without Core Text's axis values, the advances did not match. |
| HarfRust's advances against Core Text's for other fonts, on iOS simulators (2026-12-15) | Within 0.001 pt for the system font's bold, SF Mono, PingFang, Kailasa, Arabic, Hebrew, Thai and Korean, and different for emoji and Devanagari |
| The tracking that Core Text adds to a glyph, as its advance from `CTFontGetAdvancesForGlyphs` minus its advance in Core Graphics, on the iOS 27.2 simulator (2026-12-20) | `.SFUI-Regular` and the hidden faces of SF and PingFang for other scripts took what their `trak` table gives at the point size without its fraction, such as 30 units for SF Devanagari at 14 pt and 12 for `.SFUI-Regular` at 53 pt, where the tables give 30.8 and 12.5. Helvetica and Times took none, and neither did PingFangSC-Regular, although it has the same `trak` table as PingFang's hidden faces. Each glyph with an advance in its font's `hmtx` table and after shaping took it, so the Devanagari vowel sign े, which kerning gives an advance, took none. |
| The system font's default instance against the 17 pt instance that Core Text uses (2026-12-15) | 12% narrower |
| Latin line breaks of TextKit against a first layout in Rust, on an iOS simulator (2026-12-15) | TextKit broke earlier at the same width, with either of two shaping setups, for a cause not yet known |
| "1111111111" in the 17 pt system font (2026-12-15) | 74.5 pt without the monospaced-digit feature, 102.8 pt with it |
| Hangul word priority in TextKit 2 (2026-12-15) | Changed where a Korean sample broke at 233 of 281 widths, and where an English sample broke at none |
| `.standard` in TextKit 2 against push-out and Hangul word priority set together, on the iOS 27.2 simulator (2026-12-24) | Broke 197 texts in many scripts alike at nine widths and in four fonts, on devices set to English, Japanese and German. It had no effect beyond these two. |
| Push-out in TextKit 2, on the iOS 27.2 simulator (2026-12-24) | Moved one line end in 36 of 1,773 layouts of those texts in the 17 pt system font, always the last word of a first line whose rest was one word of at most 10 UTF-16 code units. In the body font on a device set to Japanese or German, it moved other line ends too. |
| Lines that moved in TextKit 2 under Hangul word priority while 71 of those texts grew word by word, in the body font at 250 and 361 pt, on the iOS 27.2 simulator (2026-12-24) | On a device set to English, none of the 4,912 steps moved a line. With Japanese or Simplified Chinese first, about 445 of them did. Korean moved lines in 180 steps and German in 54. In the 17 pt system font, no step moved a line in any of these languages. |
| A space followed by a combining mark or a joiner in TextKit 2, on macOS 27.0.1 and the iOS 26.5 and 27.2 simulators (2026-12-18) | Broke between the space and the mark under both line break strategies and started the next line with the mark |
| TextKit 2's breaks where ICU4X's rules for Unicode 15.1 and 18 differ away from quotation marks, on macOS 27.0.1 and the iOS 26.5 and 27.2 simulators (2026-12-21) | In 954 short strings, one for each such difference found, TextKit broke as the rules for Unicode 17 do in all of them, as those for 18 do in 792 and as those for 15.1 do in 162 |
| Places in 31,482 public replies, away from quotation marks, where a set of rules and the one of Unicode 17 disagree on whether a line can break, on macOS (2026-12-22) | 80,775 for the rules of Unicode 15.1, of which 1,871 are in lines without code, a table or a formula, and 6 for the core's |
| Lines of the core and of TextKit 2 in 518 paragraphs of those replies whose breaks differ between the rules of Unicode 15.1 and the core's, at 18 widths from 160 to 500 pt, on the iOS 27.2 simulator (2026-12-22) | At the standard text size, 902 of 9,324 layouts differed with the rules of 15.1 and 11 with the core's. At the largest size, where many words are wider than a line, 3,963 and 1,927 did. |
| TextKit 2's breaks at quotation marks without a space beside them, by the first of the preferred languages, on the iOS 26.5 and 27.2 simulators (2026-12-21) | `里\|“word”\|中` and `里\|‘word’中` in English, Simplified Chinese and Korean, where a bar is a break. `里\|“word”\|中` and `里‘word’\|中` in Traditional Chinese. `里“word\|”\|中` and `里‘word’\|中` in Japanese. `里“word”\|中` and `里‘word’\|中` in German and French. UAX #14 has no break in either text. |
| Lines of the core and of TextKit 2 in 1,200 random Chinese, Japanese, Korean and mixed paragraphs at six widths from 240 to 500 pt, with English first, on the iOS 26.5 and 27.2 simulators (2026-12-21) | Of the 600 paragraphs with quotation marks, 197 differed at the standard text size and 290 at the largest, where 398 and 508 did with the rules for Unicode 15.1. Of the 600 without them, 5 differed at each size with either rules. |
| Lines of the core and of TextKit 2 in 16 paragraphs of Thai, Lao, Khmer and Burmese at each whole width from 150 to 700 pt, with English first (2026-12-22) | None of the 8,816 layouts differed on the iOS 26.5 simulator. On the iOS 27.2 simulator, two Thai ones differed, each at a width where a word fit one engine by less than 0.01 pt and not the other. |
| ICU4X's dictionaries for Thai, Lao, Khmer and Burmese in icu_segmenter_data 2.4.0 (2026-12-15) | 1,036,109 bytes |
| Fallback after Hangul, with TextKit's font fixing and with a `CTLine`, on iOS simulators and macOS 27 (2026-12-15) | Font fixing put 漢字 and 、 in PingFang alone or after a space, and in Apple SD Gothic Neo directly after Hangul. A `CTLine` put the last two characters of 漢字한국어漢字 in PingFang, where font fixing chose Apple SD Gothic Neo. |
| The glyphs of ❤︎ in the font that TextKit's font fixing picks, on macOS 27.0.1 (2026-12-15) | Zapf Dingbats, with glyph 115 for U+2764 and none for U+FE0E |
| The fonts that TextKit's font fixing and a `CTLine` pick for two hearts in a row, on macOS 27.0.1 (2026-12-15) | Apple Color Emoji for ❤️ and Zapf Dingbats for ❤︎, both in ❤️❤︎ and in ❤︎❤️, and Zapf Dingbats for a bare ❤ after ❤️. Apple Color Emoji maps U+2764 to its color glyph 338. |
| The glyphs of 🇯🇵, 1️⃣ and a lone regional indicator in Apple Color Emoji, on macOS 27.0.1 (2026-12-15) | The character map gave glyphs without an `sbix` image, 25 and 31 for the regional indicators and 6, 42 and 15 for the keycap's characters. Shaping turned each sequence into one glyph with an image, 491 and 139. A lone U+1F1EF kept outline glyph 25 in Apple Color Emoji, which both the provider and TextKit's font fixing chose for it. |
| Fonts for 中 followed by U+0301 and for 漢**字**, with TextKit's font fixing and the system font's cascade list, on macOS 27.0.1 (2026-12-15) | For 中 followed by U+0301, `CTFontCreateForStringWithLanguage` returned PingFang, which has no glyph for U+0301. Font fixing chose Hiragino with glyphs 2980 and 127. Of the 41 fonts in the cascade list, the first that covers both characters is the 11th, and it gave the same glyphs. In 漢**字**, font fixing chose PingFang Regular and PingFang Bold. |
| The color tables of `NotoColorEmoji.ttf` in the Android 9 and 10 SDKs (2026-12-15) | `CBDT` and `CBLC`, with no `sbix` or `COLR` table. The library supports Android from version 8. |
| The tables that Core Text counts as color glyphs, in `CTFontTraits.h` of the iOS 27.3 SDK (2026-12-15) | `sbix`, `COLR` and `SVG ` |
| Memory that the layout crate's typesetter keeps after a layout, on an M-series Mac (2026-12-16) | At most 323 bytes for each byte of text, for tabs with a style run for each byte in a line without a width. Latin text took 94 to 168 bytes, and Chinese, Arabic, Devanagari, emoji and stacked marks took 21 to 84. The cost grew linearly from 1,024 to 4,096 bytes. A fresh typesetter added 0.8 µs to the layout of a paragraph of 16 bytes, which is 9%, and 4.7 µs to those of 1,024 and 4,096 bytes, which is 2.2% and 0.6%. Of the paragraphs in the two benchmark replies, 95.4% and 79.2% hold at most 1,024 bytes. |
| Layout of a whole paragraph with fallback, on one core of an M-series Mac (2026-12-17) | Three paragraphs of Chinese and three of Latin, of 20,000 UTF-16 units, as long as the 64 KB of `fixtures/documents/paragraph.md` and as long as the 318 KB reply. Chinese in the system font, where a provider gave each Han character Hiragino Sans GB, took 13.2, 13.8 and 44.1 ms, and 11.3, 11.5 and 35.5 ms set in Hiragino Sans GB itself, so fallback added 17 to 24%. The Latin of `paragraph.md` took 3.2, 10.7 and 54.8 ms, within 1% of its time without fallback. Analysis of the whole Chinese paragraph took 0.8, 0.9 and 4.1 ms. The times are the median thread CPU time of seven runs on a busy machine. |
| Analysis of a whole paragraph, on one core of an Apple M5 Max (2026-12-22) | The Latin of `fixtures/documents/paragraph.md` without its marks for emphasis and code, repeated to the length, took 2.3 ms at 47 KB, 3.2 ms at 65 KB and 15.3 ms at 318 KB. The times are thread CPU times, the medians of three runs at a load average of 17 to 22. |
| Layout of a paragraph as long as the longest one in the public replies, on one core of an Apple M5 Max (2026-12-22) | The first 6,225 characters of `fixtures/documents/paragraph.md`, with its bold text and code, took 2.5 ms at 370 pt, the median of 31 runs of thread CPU time on a busy machine. |
| What `CTFontCreateForStringWithLanguage` returns for a range, on iOS simulators and macOS 27 (2026-12-15) | One font and no covered range. For the whole of 中文😀ไทย it returned PingFang, which covers two of the seven code units. |
| Decorations that TextKit 2 draws at a scale of 4, on the iOS 27.2 simulator (2026-12-16) | A background spans the advance of its run, with both edges moved left to whole pixels, and from the ascent of the tallest font on the line above the baseline to the descent of the deepest one below it. A strikethrough and an underline are 1 pt thick and reach about 0.44 pt past their run, 4.749 pt above and 1 pt below the baseline. |
| Marks and positioning features under a font matrix that slants by 0.25, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | In Times New Roman and Arial, Core Text put each mark's origin at its base's origin plus 1.25 times its distance from that origin, to within 0.01 pt, and did not move it for its height, for Latin marks and Hebrew points alike. Bodoni 72 and Helvetica Neue hold no `GPOS` table, the table in which a font positions glyphs against each other. In them Core Text kept the center of each mark's ink where it is in upright text. To do so it moved the mark's origin along the baseline by 0.25 times the height of that center in the glyph, to the left for a mark above the baseline and to the right for one below it, also with an a of 1.25 or a d of 1.5. A circumflex in Bodoni 72 moved 2.5 pt. Arial Hebrew attaches its points through its `kerx` table, the table of Apple's font format that kerns and attaches glyphs, and Core Text placed them by the same rule as in Times New Roman. It scaled the advance that `palt` took from a punctuation mark in Hiragino Sans by 1.25, as it scales kerning. |
| Letters that `GPOS` joins through cursive attachment, under a font matrix that slants by 0.25, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | In Noto Nastaliq Urdu, Core Text put each glyph of a joined word at 1.25 times its upright distance from where the joined letters start, so a word of two letters ended 5.0 pt further along. Each run of joined letters started its own scaling. The core matched Core Text upright. |
| A mark that starts a line under a font matrix, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | Core Text moved the mark until the left edge of the box that `CTFontGetBoundingRectsForGlyphs` gave for it reached the pen, as it does without a matrix. For four marks in Arial and Times New Roman under five matrices, that box held the corners of the glyph's upright bounding box after the matrix rather than the slanted outline. A grave accent in Arial at 17 pt under a slant of 0.25 thus moved 1.22 pt, though its outline starts 0.64 pt left of its origin. |
| Kerning with `halt` on, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | Core Text dropped the kerning between A and V in Hiragino Sans and Hiragino Mincho with `halt` on, set as an OpenType tag or as Apple's type 22 selector 6, and kept it with `palt` on. A `halt` value of 2 acted as 1. With `halt` and `palt` both on, in either order, the advances were those of `halt` alone. |
| Kerning with Apple's text spacing settings, in a `CTLine` on the iOS 26.1, 26.5, 27.0 and 27.2 simulators (2026-12-17) | On iOS 26.1 and 26.5, Core Text dropped the kerning between A and V in Hiragino Sans with any setting that `CTFontCopyFeatureSettings` reported with type 22, the text spacing type. That covered `palt`, `pwid`, `pkna`, `twid`, `qwid`, selector 8, and `vpal` and `vhal`, which it reported as selectors 5 and 6 of that type. It still applied `palt`, but not `vpal` or `vhal`. On iOS 27.0 and 27.2, only `halt` dropped the kerning. |
| Features for vertical text in horizontal text, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | In Hiragino Sans, Core Text ignored `vkna`, `vpal` and `valt`, and it left `vert`, `vrt2`, `vkrn` and `vrtr` out of the font's settings. It ignored `vhal` in a new process, but once the process had made a font with `halt` on, a font with `vhal` on took the advances of `halt`. In a test font with a substitution under each feature, it applied `vchw` and `vrtr`, and it ignored `falt` and the other features for vertical text. |
| Apple's feature selectors in a test font with a substitution under each of 64 OpenType features, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | Each selector that `CoreFontState` pairs with a feature turned that feature on or off. Proportional text turned on both `pwid` and `pkna`, or `pkna` alone in a font without `pwid`, and historical ligatures turned on both `hlig` and `hist`. `CTFontCopyFeatureSettings` reported historical ligatures as type 1 selector 22 and type 40 selector 0, and it kept type 3 selector 14, which turned on `unic`, and type 4 selector 2, which turned on `vrtr`. The SDK's headers name none of these four selectors. Character alternative selector 0 changed Devanagari MT from macOS 27, as `aalt` at 0 did. The selectors for required ligatures on and off and for old small caps changed nothing in that font, though they change Sathu from macOS 27, Geeza Pro and Hoefler Text. |
| Settings of one feature in both forms, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | In Hiragino Sans, `aalt` at 1 followed by Apple's selector 2 of character alternatives gave the second alternate, and the reverse order gave the first. `CTFontCopyFeatureSettings` listed the settings from the one set last. Of two settings in the same form, it kept only the later one, and it left out a setting that equals the feature's default. |
| OpenType feature values above 1 in a test font with three alternates under each of 65 features, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | `CTFontCopyFeatureSettings` reported most settings of a feature that Apple's selectors cover with a feature type and selector as well, and Core Text then turned the feature on whatever the value. For `aalt` the selector was the number of the alternate. It reported `swsh` and `cswh` at 2 and 3 without a type and selector and picked that alternate, but at 4 it reported the selector that turns them on and picked the first. It passed the value of `salt`, `nalt` and the other settings without a selector to the font, so a value past the last alternate changed nothing. A conversion that keeps the value only without a selector, other than for `aalt`, gave Core Text's glyph for all 325 settings from 0 to 4. |
| Line boxes in TextKit 2 under a font matrix, on macOS 27.0.1 (2026-12-17) | Each line's baseline sat at Core Text's ascent rounded to a whole point, and its height added the descent rounded. Core Text computed the ascent in `f64` as the `hhea` ascender times the product of the size over the units per em and d, for all 4,347 combinations of nine fonts, 23 sizes and 21 values of d tried on the iOS 27.2 simulator. An ascender of 750 units per 1,000 at 18 pt gave 13.499999999999998 and a baseline of 13, and Zapfino at 32.8 pt gave 61.49999999999999 and 61. Apple Color Emoji at 28.5 pt and 30 pt took the metrics of a font 0.0001 pt larger, so 28.5 pt gave an ascent of 28.5001 and a baseline of 29. |
| The empty line after a last paragraph that holds nothing but a line end of one character, in TextKit 2 on macOS 27.0.1 (2026-12-18) | The texts were a lone `\n` and three texts that end in two line ends after `a`, which were `a\n\n`, `a\r\r` and `a\n\u2028`. Each was laid out in Arial at 17 pt, Times New Roman at 30 pt and Menlo at 9 pt. Each ran once with the default paragraph style and once with a minimum line height of 30 pt and line spacing of 4 pt. In all of them, the empty line was 14 pt high with its baseline 11 pt below its top, and it started 14 pt below the top of the line before it. Its caret sat at the left edge in right-to-left text too, where the empty line after `a\n` has its caret at the right edge. A form feed, U+0085 or U+2028 before the last line end, or a carriage return before a final line feed, gave the empty line the font's height instead. |
| Line spacing around a paragraph that holds nothing but a line end of one character, in TextKit 2 on macOS 27.0.1 and the iOS 26.5 and 27.2 simulators (2026-12-18) | With line spacing of 4 pt, the line of a paragraph that held nothing but a line feed, a carriage return or U+2029 started at the bottom of the line before it and was 4 pt taller than its font makes it, with its baseline where the font puts it. The lines after it kept their places. |
| The same empty line on the iOS 26.5 and 27.2 simulators (2026-12-18) | It was 13.8 pt high with its baseline 11.04 pt below its top, where macOS gave 14 pt and 11 pt. The simulators also left the fonts' ascent and descent unrounded, so a line of Arial at 17 pt was 19.5483 pt high where macOS made it 19.5562 pt. |
| Line boxes in TextKit 2 on the iOS 26.5 and 27.2 simulators (2026-12-20) | Each line held the largest ascender that UIKit gave a font of the attributed string above its baseline, and below it the largest sum of a font's leading and its negated descender, unrounded. A negative leading moved the lines after the first up unless a minimum line height held them, and under the renderer's minimum of the font's `lineHeight` it counted as 0. On the 27.2 simulator, a font that fallback picked counted only once `fixAttributes(in:)` had named it in the attributes. UIKit gave the body style at the default size a leading of 1.71 pt that the font's `hhea` table lacks, and it gave Helvetica an ascender 0.15 em above the one that Core Text gives. With those metrics, the core's lines matched TextKit's to within 0.01 pt for 15 fonts on both simulators, among them five Dynamic Type sizes, fonts under a matrix and text that falls back to other fonts. Fonts with a negative leading were checked only under that minimum. On both simulators, a line of emoji below another line of emoji did not grow, where the core grows it by a whole point for its ink. |
| Advances under a font matrix, in a `CTLine` on the iOS 27.2 simulator (2026-12-17) | Core Text scaled the advance that a glyph has in its font, with the system font's tracking, by a, and the kerning between two glyphs by a + c. Positions matched that to within 0.0001 pt in Times New Roman, Helvetica Neue and the system font under six matrices, one with a b of 0.2 and two with a d of −1 among them, and the baseline stayed level. `CTRunGetPositions` gave positions before the run's text matrix, which equals the font's matrix. |
| Kerning from a `kern` or `kerx` table, in a `CTLine` on macOS 27.0.1, and the lines around it in TextKit 2 on macOS 27.0.1 and the iOS 26.5 and 27.2 simulators (2026-12-18) | Core Text added the whole adjustment between two glyphs to the advance of the first, where HarfRust 0.16.2 gives the second glyph half of it as an offset and the same change to its advance. With the whole adjustment on the first glyph, the core's advances matched a `CTLine` at 17 pt for 1,875 of 2,132 short texts in the 59 system fonts that kern through such a table, against 1,191 with HarfRust's split, and no glyph drew elsewhere. The core keeps the split in Devanagari Sangam MN and Khmer MN, whose `GPOS` tables also hold `dist`, and moving the adjustment there as well matched 38 more texts. Core Text kerned V and a space across U+200B in Times New Roman, but not across U+0301, which left V its whole advance. TextKit 2 broke `i L x` in Times New Roman at 18.8 pt as if it kerned L and the space with U+00AD, U+200B, U+2060, U+2061 or U+FEFF between them, and as if it did not with U+200C, U+200D, U+034F, U+02DE, U+0301 or U+200B followed by U+FE0F. TextKit 2 broke 39 texts in Times New Roman and Arial around such kerning the same way on macOS and on both simulators, with the standard strategy and without one. |
| Kerning across marks and the characters that shaping hides, in a `CTLine` on macOS 27.0.1, and the lines around it in TextKit 2 on macOS 27.0.1 (2026-12-21) | Between the letters of 16 kerned pairs such as A and V at 40 pt, Core Text did not kern across U+0301, U+0308, U+0323, U+200C, U+200D or U+FE0F, nor across U+034F in Helvetica, Times and Avenir Next, which map it. It kerned across U+00AD, U+200B, U+2060, U+FEFF and U+FE00, across U+034F in SF Pro and Optima, which do not map it, and in Arial, whose `GDEF` table classes its glyph as a mark, and across a mark in SF Arabic, whose `GDEF` table classes the mark's glyph as one. Without HarfRust's kerning across the others, the core's width matched a `CTLine` for 6,725 of 6,832 such texts in 18 system fonts, against 5,766 with it, and for 471 of 480 in SF Pro, against 316, and no font matched fewer. In SF Arabic at 30 pt, U+200C between two letters matched in 192 of 216 texts, against 164. The other 24 kept another form of the letter before U+200C, which HarfRust picks by looking past it. `AVAV`, U+200C or U+0301 and `AVAV` then broke as TextKit 2 breaks it at all 370 widths from 30 to 399 pt in Helvetica, SF Pro and Times, where the core broke it so at 361, 361 and 354 before it kept the paragraph's glyphs at a break inside a word and at 345, 348 and 327 after. |
| Kerning of punctuation in Hebrew text, in TextKit 2 on the iOS 27.2 simulator and in a `CTLine` on macOS 27.0.1 (2026-12-21) | In the 53 pt system font, TextKit 2 gave a comma before a space in Hebrew text an advance of 9.11 pt, with the kerning of the pair, and the core gave it 11.70, because HarfRust shaped it without the font's `GPOS` table. The text after the comma on its line lay 2.59 pt left of TextKit 2's, and the drawings of five right-to-left blocks at the largest text size differed from TextKit 2's in 8,832, 4,120, 693, 346 and 346 pixels. Shaped as Old Italic, a comma or a period before a space kerned as in TextKit 2, and those blocks drew alike, as did the bold Hebrew heading at the standard size. Lucida Grande's interface face draws Hebrew letters and has no script for Hebrew in its `GPOS` table, and HarfRust kerned a line of its Hebrew letters with a comma, a space and a period through its `kern` table to 1,093.36 pt at 53 pt, the width of a `CTLine`. |
| Where TextKit 2 draws Apple Color Emoji, on the iOS 27.2 simulator (2026-12-19) | TextKit drew each line from its origin on the baseline. Core Graphics moved each image to whole pixels from that origin, so an origin off the pixel grid left the image resampled and one row taller. Drawn with `CTFontDrawGlyphs` from the same origin, 240 of 240 lines matched TextKit in every pixel, at 11 to 34 pt, at scales of 2 and 3 and at five fractions of a pixel. Drawn at the same positions without that origin, 216 differed, by up to 212 levels. |
| How finely Core Graphics resamples an Apple Color Emoji image for its origin's fraction of a pixel, on the iOS 27.2 simulator (2026-12-19) | At 17 pt, moving the origin across one pixel in steps of 1/1,024 changed the image only at multiples of 1/256. Along x, an origin exactly on a multiple often drew differently from the origins on either side of it. At 56 and 58 pt at a scale of 3, images whose origins were 1/65,536 of a pixel apart differed by up to 47 levels in a row or a column, in 1% of 600 random origins, wherever the image lay in the context. Bitmaps drawn at the origin's fraction in steps of 1/2³¹ matched `CTFontDrawGlyphs` in every pixel for 2,400 random origins at 28 to 58 pt and scales of 2 and 3, and for 600 at 58 pt at a scale of 3. |
| The opacity of Apple Color Emoji in text whose color is translucent, on the iOS 27.2 simulator (2026-12-19) | `CTFontDrawGlyphs` and TextKit drew the image opaque for gray, sRGB, extended sRGB and Display P3 colors with an alpha of 0.5 or 0.6, `secondaryLabel` among them. |
| Glyphs that overlap in one call of `CTFontDrawGlyphs`, for 312 fonts on the iOS 27.2 simulator, the installed ones and the system font's fallbacks for 18 scripts (2026-12-20) | Each font drew up to 26 characters twice, overlapping, in one call. In 39 fonts every pair came out as the largest coverage of the two glyphs in each pixel, filled with the color once. They were the fonts that hold the letters of a joining script, such as Arabic or Mongolian, or of Devanagari, Bengali or Gurmukhi, Arial and Times New Roman among them. In 271 fonts, Helvetica and the Hebrew, Thai and CJK fonts among them, the second glyph of every pair blended over the first. The system font blended every pair but two underscores, and Zapf Dingbats held none of the characters. No documentation describes which fonts merge. Asking each font about its first glyphs by index, as the renderer does, gave the same answer as the pairs for each of the 310 fonts that drew alike, at scales of 2 and 3. |
| Apple Color Emoji under a font matrix at 40 pt on the iOS 27.2 simulator (2026-12-17) | `CTFontDrawGlyphs` drew the bitmap at the font's size whatever the matrix. `CTLineDraw` drew it with the matrix divided by the length of its column (c, d) when that length was above 1, so a d of 2 halved the image's width and a d of 0.5 halved its height. Both drew outline glyphs with the whole matrix. |
| The fonts that TextKit's font fixing picks for a cluster after another, on macOS 27.0.1 (2026-12-17) | Apple Color Emoji for ❤ after 😀 or ☕, and after 🇯🇵 or 1 followed by U+FE0F and U+20E3. Apple Color Emoji also for ✉ and ☀ after 😀. After ❤, ✉ or ☀ followed by U+FE0F, the bare characters take the fonts that `CTFontCreateForStringWithLanguage` picks for them alone, which are Zapf Dingbats for ❤, Menlo for ✉ and Hiragino for ☀. In 😀✉☕ with U+FE0E after ✉, Menlo for ✉ and Apple Color Emoji for ☕. Menlo for both characters of ✉☕, and Apple Color Emoji for ☕ after ✉ followed by U+FE0E. Hiragino for both characters of ☀漢, and PingFang for 漢 after ☀ followed by U+FE0E. |
| Fallback by the core against TextKit's font fixing, for 51 samples in 17 pt fonts on the iOS 26.5 and 27.2 simulators (2026-12-17) | The fonts that the core picked drew each of their glyphs with the outline and advance of the fonts that font fixing chose, and the glyph ids matched a `CTLine` of the fixed text in every sample. The comparison of ids leaves out one glyph. In a font that lists no sequence for a character and the variation selector after it, HarfRust shaped the selector into the font's space glyph, which has neither an outline nor bounds, where Core Text drew no glyph for it. The faces of PingFang share one set of glyphs and map 辻 to different ones, so only the ids tell PingFang HK from PingFang SC. For 中 followed by U+0301, the core picked .AppleJapaneseFont where font fixing chose Hiragino, and both drew the same glyphs. Font fixing gave U+E000 LastResort, although STIX Two Math in the cascade list maps it, and gave 你好世界 after it PingFang. It moved ☺ followed by U+FE0E from Menlo to Courier New, although neither font maps U+FE0E or lists the sequence. It gave ✉ after ✉ followed by U+FE0E Apple Color Emoji, although Menlo, which the first ✉ takes, covers ✉. It kept ☕ in Menlo, which has an outline glyph for it, and Core Text drew that glyph. On iOS 27.2 it gave ㊗ after 漢 Apple Color Emoji, although the font that 漢 takes maps ㊗, because that font's character set leaves ㊗ out. It gave e Courier New in Menlo whose descriptor holds an empty character set. In Georgia it gave e followed by U+0332 after あ Times New Roman, although Hiragino Mincho, which あ takes, covers both. It gave ⚙︎ after 🂡 Menlo, although Apple Symbols, which 🂡 takes, maps ⚙ and U+FE0E, and it kept ⚙︎ in Apple Symbols as the font of its run. In Georgia it gave 辻 followed by U+E0100 after あ PingFang HK, although Hiragino Mincho lists that sequence. In the system font it gave 辻 followed by U+E0100, and A followed by U+FE00, PingFang HK, which holds a record for both selectors and lists neither sequence. It gave 辻 followed by U+E010A Hiragino Sans, and it kept 辻 followed by U+E01EF, which no font holds a record for, in PingFang SC. It moved 辻 followed by U+E0100 from Hiragino Sans whose descriptor limits it to 辻 to PingFang HK, although Hiragino Sans lists that sequence. It gave ⛳ followed by U+FE0E and U+FE00 in Apple Color Emoji STIX Two Math, and U+115F followed by U+FE00 in the system font Apple SD Gothic Neo, as it gives U+115F alone. It gave ☀ followed by U+FE0E and U+FE00 in Apple Symbols Hiragino Sans, which does not cover U+FE0E, and kept ⚪ followed by U+FE00 in Hiragino Sans, which draws ⚪ as an outline. In Helvetica Neue whose descriptor lists PingFang SC and Hiragino Mincho W6 as its cascade list, it gave 中 followed by U+0301 Hiragino Mincho W6. |
| A followed by U+FE0F in Georgia, with TextKit's font fixing, a `CTLine` of the fixed text and TextKit 2, on the iOS 26.5 and 27.2 simulators (2026-12-17) | Font fixing kept Georgia, while the line drew A in Times New Roman. TextKit 2 made the line 12.28 points wide, the advance of A in Times New Roman, where A in Georgia takes 11.41. `CTFontCreateForStringWithLanguage` picked Times New Roman for the cluster on iOS 27.2 and Helvetica on iOS 26.5. |
| Cascade lists and fallback fonts under a font matrix, on the iOS 27.2 simulator (2026-12-17) | `CTFontCopyDefaultCascadeListForLanguages` gave the system font 43 fonts at 11, 17 and 28 points, regular and bold, for no language and for `ja`, `zh-Hans` and `en`. It gave Menlo 39, Georgia 40 and Helvetica Neue 38. The fonts of the list had no matrix. `CTFontCreateForStringWithLanguage` and font fixing gave 漢 after a system font that slants by 0.25 the font PingFang with that matrix. |
| The fonts that TextKit's font fixing gives the characters of a cluster that no font covers, for 11,917 clusters in 5 fonts at 17 pt on the iOS 27.2 simulator (2026-12-25) | 6,222 clusters took more than one font. In 6,219 of them, each character that draws took the font of the character before it when that font has the character, where LastResort counts as having none. Otherwise it took the text's font when that has it, and else the font that `CTFontCreateForString` picks for the character alone. Most of the clusters held one or several of 152 marks after one of 27 bases, which were letters of 15 scripts, emoji, digits and symbols. The other 1,813 held each other combining mark of Unicode after one letter, mostly of the mark's own script. |
| Where a `CTLine` of the fixed text puts a mark from another font than its base, for 152 marks in the 17 pt system font on the iOS 27.2 simulator (2026-12-25) | After letters of 10 scripts that run from left to right, the marks without an advance lay where the rules for a mark that its own font does not attach put them, with the x-height and the cap height of the mark's font. A nonspacing mark took no advance there, whatever its font gives it. The 24 marks whose glyphs the `GDEF` table of STIX Two Math classes as bases stayed at the pen. So did all marks after an emoji, and those after กี. |
| Caret stops in TextKit 2, on macOS 27.0.1 (2026-12-18) | The stops followed extended grapheme clusters. क्षि and स्ते were one stop each, and so were a family emoji and each flag. Hangul jamo L, V and T made one stop. TextKit 2 had no stop between b and a zero-width space after it, and it had a stop between ก and ำ, which UAX #29 joins into one cluster. It did the same in กำลัง on the iOS 27.2 simulator. |
| Carets inside a ligature in TextKit 2, on macOS 27.0.1 (2026-12-18) | Zapfino's ligatures and lam-alef in four Arabic fonts, SF Arabic among them, divided their advance evenly. Hoefler Text placed the stops inside ffi unevenly, as its `lcar` table gives them. The `GDEF` tables of SF, SF Arabic and SF Devanagari hold no ligature caret list, and neither does Thonburi's. |
| Carets of TextKit 2 against the core's, for 11 samples in the 17 pt system font on the iOS 26.5 and 27.2 simulators (2026-12-18) | 372 of 398 carets lay within 0.01 pt, also in pointed Hebrew such as שָׁלוֹם, where a mark comes before its base letter with a negative advance and TextKit 2 puts the cluster's edge at the letter. The other 26 lay between two glyphs that kern, in lines that held right-to-left text. There TextKit 2 put the caret where `CTLineGetOffsetForStringIndex` puts it, where the boundary would lie without the kerning, up to 0.33 pt from the glyphs' edge where the core puts it. On iOS 27.2, in a line of one font, TextKit 2 put the caret on the edge, as after F in `Fa ab`. A combining mark or text in a fallback font in the line made it leave the kerning out, as after F in `Fa日`. |
| Emoji and Devanagari carets of TextKit 2 against the core's, on the iOS 26.5 and 27.2 simulators (2026-12-18) | The core advanced each of the sample's four emoji 6 pt less than TextKit 2, so the carets after them lay from 6 to 24 pt apart. It advanced 👍🏽 17 pt in .AppleColorEmojiUI at 17 pt, where `CTFontGetAdvancesForGlyphs` gave 23 pt for the same glyph. In नमस्ते क्षत्रिय हिन्दी, 9 of 20 carets differed by up to 0.68 pt, because the core placed glyphs otherwise than a `CTLine`. |
| Glyph placement by Core Graphics drawing in place, against bitmaps placed on the grid, on the iOS 27.2 simulator (2026-12-15) | Outline glyphs sat on whole pixels in y. In x they took one position at a font size from 100/3 pixels up, two positions, 0 and ½, from 50/3 pixels, and three below that. A color glyph's image rounded to the nearest pixel in 960 of 960 placements at every size from 10 to 36 pixels. |
| The largest glyph bitmaps in the default styles at the largest text size, `accessibilityExtraExtraExtraLarge`, and 3x, on the iOS 27.2 simulator (2026-12-20) | Level 1 headings were 58 pt and body text 53 pt. The largest bitmap was U+FDFD in the Urdu font among a heading's fallback fonts, at 725 by 329 pixels and 238 KB. The largest color bitmap was a keycap of Apple Color Emoji, at 180 by 180 pixels and 130 KB. In STIX Two Math sized for a heading, at 62.3 pt, the display variant of ⨌ was 431 by 444 pixels and 191 KB, and the tallest glyph, the twelfth size of ⟨, was 112 by 719 pixels. The check took each glyph's ink bounds with the bitmap's padding, for the 400 largest glyphs of each font by the bounds that the font reports and for every glyph of Apple Color Emoji. |

## Drawing prototype

A prototype drew the glyph runs of today's TextKit layouts with Metal and compared it with today's Core Graphics tiles, drawn asynchronously or synchronously, on the same build (2026-12-15). The prototype still held TextKit's layouts, so its memory includes them. These numbers shaped the decisions in [Drawing on iOS](TextEngine.md#drawing-on-ios), and they do not measure the core's layout. Each row names the number of drawables and the atlas it used.

The prototype had two atlases. The fixed atlas preallocated 32 MB, 4096 by 4096 pixels of gray and 2048 by 2048 of color, and it never grew or evicted. The growing atlas started at 256 KB and doubled up to 4 MB of gray and 4 MB of color, and once over that cap it reset everything at the next frame start. Every run on the growing atlas with its default cap peaked at 640 KB without a reset.

| Measurement | Drawables | Atlas | Result |
| --- | --- | --- | --- |
| Waiting for the next drawable | 2 | Growing | 14.9 ms of the main thread at the median, 662 frames in 10 s of the long reply against 1,259 for tiles, and one stall of 999 ms in the conversation |
| Frames of the long reply | 3 | Growing | None over 8.3 ms, with 0.5 ms of the main thread for each render |
| Drawables for the visible area at 3x | 3 | None | About 34 MB |
| Footprint while the 318 KB reply scrolls, on `main` at a042c03 | 3 | Growing | 159 MB for Metal, of which the atlas took 0.6 MB, 128 MB for asynchronous tiles, 92 MB for synchronous tiles |
| Opening the 318 KB reply, first and second time | 2 | Growing | 10.3 and 4.2 ms for Metal, 11.9 and 9.5 ms for asynchronous tiles |
| Opening the tables reply, first and second time | 2 | Growing | 3.2 and 1.5 ms for Metal, 7.1 and 4.4 ms for asynchronous tiles |
| Glyphs rasterized on the main thread in the first open of the long reply | 2 | Growing | 138 glyphs in 6.0 ms, which made it the one open where synchronous tiles won, 9.2 ms against 10.3 |
| A 15-second scroll through the conversation on the simulator | 3 | Growing, capped at 256 rows, 256 KB of gray and 512 KB of color | 217 resets and 29,201 glyphs rasterized, with a median render of 2.6 ms against 0.15 ms for the same scroll at the default cap. A cap of 128 rows gave 331 resets. |
| Waiting for the next drawable at the 95th percentile | 3 | Growing | 1.6 ms in the conversation, 0.38 ms in the long reply |
| Frames over 8.3 ms in the conversation | 3 | Growing | 10 for Metal, 3 for tiles |
| When frames reached the screen | 3 | Fixed, and again on the growing atlas | 2 refreshes after the display link's target, with and without presenting with the transaction |
| How far text lagged the scroll on the simulator while each change presented on its own | 3 | Fixed | Up to 50 pt, and none once draws were combined in `display()` |
| Layers during the scroll through the conversation | 3 | Growing | 72 created, 1 alive at the end |
| Display list drawn with Core Graphics against TextKit | None | None | 965 pixels that differ by anti-aliasing at glyph edges |
| `render(in:)` of a `CAMetalLayer` | None | None | A blank image |

## Staying in step with UIKit

A prototype drew the replies of a chat with Metal in each mode, next to UIKit markers, and compared them in a capture of the phone's screen over USB (2026-12-15). Each reply drew a red Core Animation marker and a green Metal marker every 160 points. A frame counts as apart when a pair of markers is 2 pixels or more apart. The capture ran at about 60 frames a second, while the phone ran at 120 Hz. It therefore records about every second refresh. A lag that lasts, like the pinned layer's, shows in the captured frames where the content moves 2 pixels or more in a refresh, but a short mismatch can fall between two captured frames, and a lag while the content moves slower stays under the threshold. The counts of frames apart are therefore lower bounds. The margin in these runs was half the visible height above and below. A last run under touches, on 2026-12-16, used a quarter of the visible height.

The motions moved by code were the five that [Staying in step with UIKit](TextEngine.md#staying-in-step-with-uikit) lists, except that a display link set the scroll view's content offset for the drag and the fling instead of a finger. The motions under touches were drags and flings that XCTest sent through UIScrollView's own gesture handling, for about 45 seconds in each mode.

| Mode | Motions moved by code, two rounds | Motions under touches |
| --- | --- | --- |
| Pinned to the visible area, presenting with the transaction | 0 frames apart | 202 of 1,674 moving frames apart, one refresh behind at the median, and 16 frames with a new row still blank |
| Layer with a margin of half the visible height, presenting with the transaction | 0 frames apart | 4 of 1,804 moving frames apart, each in a single captured frame where the layer redrew to cover a new part of the document, and 2 frames with a new row still blank |
| Layer with a margin of a quarter of the visible height, presenting with the transaction | Not run | 1 of 1,804 moving frames apart, by 31 pixels in a single captured frame, and 1 frame with a new row still blank. In the deceleration after the last touch, 1 more frame was apart by 20.5 pixels with a row still blank. |
| Pinned, presenting without the transaction | 0 frames apart | 190 of 1,685 moving frames apart, one refresh behind at the median |
| Pinned, drawing in the scroll view's callback | Not run | 310 of 1,639 moving frames apart, one refresh behind at the median |
| Pinned, presenting 3 refreshes after the target, as a control | 99 of 240 drag frames apart, by up to 120 pixels | Not run |

In every mode except the control, the Metal frames reached the phone's screen 2 refreshes after the display link's target. In the motions moved by code, the UIKit markers moved in that same frame. The control shows that the capture catches a lag of one refresh beyond that.

On an iOS 27.2 simulator at 60 Hz, recorded with `simctl io recordVideo` (2026-12-15), the pinned layer and the layer with a margin were 0 frames apart in all five motions moved by code. Presenting without the transaction was apart in 177 of 441 drag frames there, so the simulator shows that lag and the phone does not.

Touch runs of the current layer on the iPhone 17 Pro counted the captured frames apart by cause (2026-12-17). The layer had a quarter margin, took a new frame only with a drawable for it and waited for the GPU before a move. Each run sent drags and flings through XCTest for about 70 seconds over a chat of short replies and one long reply. Only the long replies carried markers, so a check for text that is blank in one captured frame and back in the next two also counted blanks in the short replies. The builds logged every layout, draw and present, which tied each frame apart to its cause.

| Build | Runs | Moving frames checked | Long reply moved without its drawable | Short reply moved without its drawable | New reply showing another reply's text | Whole layer a refresh behind | Layer moved before its cell moved |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `main` at 0264091 | 3 | 5,406 | 7 | 0 blank, shifts not measured | 0 | 2 | Not traced |
| Current layer | 3 | 5,174 | 5 | 0 | 1 | 0 | 0 |
| Current layer, also drawing at the first scroll turn and moving at rest | 6 | 10,826 | 5 | 4 | 0 | 0 | 0 |

In all three causes left on the current layer, a drawable reached the screen a refresh after the layer change of its transaction, as [Staying in step with UIKit](TextEngine.md#staying-in-step-with-uikit) describes. Before the surface updated in its layout pass, 9 traced runs showed 7 frames where the layer moved with the content offset before the collection view moved its cell. Drawing once at the first scroll turn after a rest, and moving the layer to the middle of the visible area at rest, gave no clear gain.

Waiting for the GPU before a move costs the main thread. In a drag moved by code, a draw that moved the layer waited 1.5 ms at the median and 2.9 ms at most, against 0.3 ms and 1.5 ms on `main`, which waited only until the command buffer was scheduled. Under touches, every one of the 68 to 71 draws in a run moved or showed a layer, and they waited 1.5 to 1.7 ms at the median and 8.5 ms at most.

The layers of a transaction stop waiting for the GPU after 1/60 s in total, and the benchmark counts the waits that time out. In three more touch runs on the iPhone 17 Pro, none of the 212 draws that moved or showed a layer reached that limit, and the longest wait was 12.2 ms. Two passes of `scroll-transcript`, `scroll-transcript-cold`, `scroll-long` and `stream-long` reached it in no draw either (2026-12-17).

A capture build held back the first drawable of every layer taken from the pool by 0.5 s, long enough to read in a recording, and scrolled `scroll-transcript` 500 points a second in 41 steps (2026-12-17). A script compared the frame 0.25 s after each step with the frame 0.85 s after it, and sorted each band of changed rows by what the earlier frame showed there. Before a layer cleared its drawable on its way into the pool, new replies showed another reply's text in 15 bands in each of two runs. With the clear, they showed it in none and were blank in 20 bands in each run, both when the clear ran in the caller's transaction and when it ran in a later turn of the main actor. A surface does not take a layer that presented in the current transaction, so these runs created 25 layers against 20.

Clearing costs the main thread. In a 20-second `scroll-transcript` on the iPhone 17 Pro, 63 layers went into the pool. With the clear in a later turn, a clear took 0.52 ms at the median and 4.0 ms at the 95th percentile, 93 to 95 ms in all, and most of it went to waiting for the next drawable. Clears in the caller's transaction took as long. In three alternating pairs against `main` at 57ea971, the clear created as many layers as `main`, 35 in each `scroll-transcript` run and 31 or 32 against 31 to 33 in `scroll-transcript-cold`. In `scroll-transcript`, hitch time had a median of 2.52 against 2.35 ms per second, and periods over one frame at 120 Hz had a median of 76 against 73. In `scroll-transcript-cold`, those periods had a median of 95 against 91 (2026-12-17).

The margin makes the layers larger. At the end of a 15-second scroll through the 318 KB reply, the drawables took 34.1 MB pinned, 51.2 MB with a margin of a quarter of the visible height and 68.2 MB with half, on the simulator and on the phone alike. On the iPhone 17 Pro, three runs of that scroll in each mode gave these process footprints, with the peak read from the kernel's footprint ledger (2026-12-16). The base is the prototype's tile mode at a042c03, which draws its tiles synchronously as `main` does from #77 on. The Metal modes used 3 drawables for each layer and the prototype's growing atlas, which holds at most 4 MB of gray and 4 MB of color glyphs. The columns above the base compare the medians of the three runs. Three runs are fewer than the five alternating pairs that [Benchmarks](Testing.md#benchmarks) asks for, so these numbers are preliminary. Five pairs against `main` follow in [Footprint on the phone](#footprint-on-the-phone).

| Mode | Footprint at the end | Above the base | Peak | Above the base |
| --- | --- | --- | --- | --- |
| Base, synchronous tiles | 116.6 to 117.1 MB | 0 MB | 141.0 to 141.7 MB | 0 MB |
| Pinned | 152.9 to 153.6 MB | 36.2 MB | 164.0 MB | 22.6 MB |
| Margin of a quarter of the visible height | 154.6 to 155.3 MB | 38.0 MB | 172.8 to 173.0 MB | 31.5 MB |
| Margin of half the visible height | 190.4 to 190.6 MB | 73.6 MB | 214.2 MB | 72.8 MB |

The pinned layer and the quarter margin stay within 40 MB of this base, and the half margin does not. Against `main`, the quarter margin misses the bar.

## Presentations on the phone

A prototype drew the same prepared glyph runs in three presentations, with the same scripted motion on the phone (2026-12-17). The layer is today's `CAMetalLayer`, which draws in `display()` and presents with the transaction. Strips are 128-point textures backed by `IOSurface`, which a render queue draws ahead of the scroll and ordinary layers show as their contents. The thread presentation drew a `CAMetalLayer` from a `CAMetalDisplayLink` on a thread of its own. With fixed heights, the benchmark's collection view took each cell's height from its reply's layout instead of sizing the cell, and the cell placed its surface with frames instead of Auto Layout. The runs used [#148](https://github.com/rorkai/rork-markdown/pull/148)'s head a4f3746, which merged into `main` as 1d7fdd3. The reversal flings through short rows and two long replies and turns back whenever its speed falls below 3,000 points a second. Each cell gives two runs of 20 seconds in rotated order, fewer than the paired runs a comparison needs, so the numbers are preliminary. Every run counted 2,395 to 2,399 display link callbacks. A turn is a busy period of the main thread in wall time.

| Presentation | Fixed heights | Turns over 8.3 ms in scroll-transcript | In fling-transcript | In the reversal | Longest turn | Peak footprint |
| --- | --- | --- | --- | --- | --- | --- |
| TextKit | No | 3, 4 | 3, 4 | 0, 0 | 10.0 ms | 61 to 74 MB |
| TextKit | Yes | 0, 1 | 0, 0 | 0, 0 | 8.5 ms | 61 to 74 MB |
| Layer | No | 46, 53 | 32, 30 | 28, 31 | 16.4 ms | 178 to 207 MB |
| Layer | Yes | 18, 18 | 17, 17 | 26, 27 | 13.5 ms | 177 to 199 MB |
| Strips | No | 3, 3 | 2, 1 | 0, 0 | 9.4 ms | 194 to 220 MB |
| Strips | Yes | 0, 0 | 0, 0 | 0, 0 | 7.2 ms | 185 to 215 MB |
| Thread | No | 3, 0 | 1, 0 | 0, 0 | 9.3 ms | 541 to 644 MB |
| Thread | Yes | 0, 0 | 0, 0 | 0, 0 | 7.1 ms | 538 to 654 MB |

With fixed heights, all 123 turns of the layer over 8.3 ms drew the layer. Taking the next drawable took 3.4 ms of such a turn at the median, and the wait for the GPU took 2.1 ms. Without fixed heights, all 27 turns over 8.3 ms of the strips, the thread and TextKit had a cell entering. The collection view layout took 3.7 ms of such a turn at the median, with 7 to 14 self-sizing passes, and code cards took up to 2.7 ms. With fixed heights, the collection view layout of a turn over 8.3 ms took 0.3 ms at the median and 2.2 ms at most. The footprint is the process's physical footprint, sampled at every 10th display link callback. The strips held a cache of up to 96 MB, a size the prototype picked without measuring. These peaks come from two runs of each scenario, not from the paired runs of the 318 KB reply that the footprint budget asks for, so they do not settle it. They show every Metal presentation more than 100 MB above TextKit.

A capture of the phone's screen over USB counted the frames apart with the markers of [Staying in step with UIKit](#staying-in-step-with-uikit), with fixed heights.

| Presentation | Frames apart in fling-transcript | Frames blank in fling-transcript | Frames apart in the reversal | Frames blank in the reversal |
| --- | --- | --- | --- | --- |
| Layer | 0 | 0 | 7 | 3 |
| Strips | 0 | 0 | 5 | 1 |
| Thread | 52 | 29 | 162 | 87 |

The layer's and the strips' frames apart were 2 to 3.5 pixels off, and the capture cannot tell offsets that small from its own noise. The layer can itself show a drawable a refresh late, as the section above records, so its offsets are no control for the strips'. A camera that films every refresh settles both. Each of their blank frames that was checked by eye showed both markers, with text under the pixel column that the count reads. The thread's offsets reached 76 points, and its blank rows were real.

## Strips on the phone

Strips replaced the layer at 30a7866. The runs below used 0e027c1, where a view keeps its tiles until each strip of its visible area is ready and the shaders come from a library compiled at build time. They ran on the iPhone 17 Pro with iOS 27.0.1, with the scenarios and the fixed heights of the section above (2026-12-18). The render queue draws two strips at a time, visible strips first. Each cell gives two runs of 20 seconds in rotated order.

| Run | Turns over 8.3 ms in scroll-transcript | In fling-transcript | In the reversal | Longest turn |
| --- | --- | --- | --- | --- |
| TextKit | 4, 4 | 3, 3 | 0, 0 | 10.7 ms |
| TextKit with fixed heights | 0, 0 | 0, 0 | 0, 0 | 7.6 ms |
| Strips | 1, 2 | 1, 1 | 0, 0 | 9.6 ms |
| Strips with fixed heights | 0, 0 | 0, 0 | 0, 0 | 7.5 ms |

No run showed a visible strip without pixels, in the first second or after it. While the first screen showed, the tiles drew in place of 8 to 15 visible strips that were not ready yet, with a strip counted again in each layout pass that found it so. At 30a7866, the first pass after the renderer was ready removed the tiles before the strips were ready, so each of 37 runs showed 5 to 15 visible strips without text in its first second.

Twenty launches timed the first screen from the start of the process to the first layout pass that showed strips in place of tiles. Each build launched five times right after an install, when Metal's shader cache is empty, and five times after a launch of the same build. Each cell gives the median and, in parentheses, the range.

| Shaders | First launch after an install | Later launch |
| --- | --- | --- |
| Library compiled at build time | 0.263 s (0.244 to 0.291) | 0.199 s (0.195 to 0.210) |
| Compiled at run time | 0.307 s (0.300 to 0.350) | 0.199 s (0.197 to 0.211) |

No launch showed a visible strip without pixels, and the tiles drew in place of 8 to 18 visible strips in each. The library saved 44 ms at the median of the first launch. A probe at 30a7866 had measured 62 ms for the compile alone and 24 ms more for the pipelines.

Five pairs of the footprint run scrolled the 318 KB reply for 15 seconds with tiles and with strips. Each run read the footprint and the peak from the kernel's footprint ledger when the scroll ended. A megabyte in this section is 1,048,576 bytes. The first three rows ran at 30a7866. Of those, the second ran a third arm in the same session as the first, with the shaders precompiled at build time, and the third ran five more pairs with a command queue of two command buffers. The last row ran at 0e027c1. Each cell gives the median and, in parentheses, the range.

| Strips arm | Tiles at the end | Strips at the end | Strips above tiles | Tiles peak | Strips peak | Peak above tiles |
| --- | --- | --- | --- | --- | --- | --- |
| Shaders compiled at run time | 80.2 MB (79.9 to 80.6) | 116.2 MB (116.0 to 117.8) | 36.2 MB (35.4 to 37.6) | 95.4 MB (94.9 to 95.7) | 138.2 MB (138.0 to 141.9) | 43.0 MB (42.5 to 47.0) |
| Precompiled shaders | 80.2 MB (79.9 to 80.6) | 116.3 MB (115.8 to 117.5) | 36.1 MB (35.8 to 36.8) | 95.4 MB (94.9 to 95.7) | 138.3 MB (138.3 to 140.1) | 42.9 MB (42.7 to 45.3) |
| Command queue of two buffers | 80.5 MB (80.0 to 80.8) | 115.9 MB (115.9 to 117.8) | 35.8 MB (35.2 to 37.8) | 95.4 MB (95.3 to 96.8) | 138.5 MB (138.4 to 140.3) | 43.1 MB (42.9 to 44.8) |
| Tiles until the strips are ready, at 0e027c1 | 80.5 MB (80.2 to 81.2) | 117.6 MB (116.3 to 118.4) | 36.5 MB (35.1 to 37.9) | 96.5 MB (95.0 to 97.1) | 138.4 MB (136.8 to 138.6) | 41.8 MB (40.3 to 43.3) |

At the end the strips stay within 40 MB of the tiles. At the peak, the runs at 0e027c1 miss it by 1.8 MB, and those at 30a7866 by 2.9 to 3.1 MB. An earlier session of five pairs at 30a7866 gave 35.6 MB at the end and 43.7 MB at the peak. The strips peaked 0.6 seconds into the scroll, after the renderer had loaded and the strips around the visible area had drawn. The miss is an open check. Step 5 takes TextKit's layouts out of the strips arm, and the check closes there or with a fix of its own.

A probe logged the footprint at each step of loading the renderer at 30a7866. With Metal's shader cache warm, compiling the shaders from source took 0.5 ms and 0.04 MB, and the device, the command queue, the pipelines and the first atlas page took 0.9 MB together. On the first launch after an install, the compile took 62 ms and the pipelines 24 ms more, while the tiles drew the first screen. The pairs show no memory saved by the library.

A view outside a scroll view counts all of its bounds as visible, so it holds every strip of its bounds, in hidden layers until they are all ready. A probe at 0e027c1 showed the 318 KB reply in one view of a fixed height outside a scroll view, 370 points wide, and read the footprint 4 seconds later and the peak. The cache's budget is 44,465,220 bytes, about 26 strips of that width. Footprints are above the footprint before the view appeared.

| Height | Strips shown | Strips at the end | Tiles at the end | Strips peak | Tiles peak |
| --- | --- | --- | --- | --- | --- |
| 2,000 points | 14 | 43.2 MB | 40.2 MB | 164.9 MB | 101.5 MB |
| 4,000 points | 28 | 72.9 MB | 70.9 MB | 218.8 MB | 132.4 MB |
| 8,000 points | 54 | 140.9 MB | 137.2 MB | 328.3 MB | 198.7 MB |

From about 3,500 points, the shown strips need more bytes than the budget. At 8,000 points they hold 88.6 MB, 46.2 MB over it, and the view ends 3.7 MB above its tiles. The peak comes while the hidden strips and the tiles of the handoff are both alive. Inside a scroll view, each view counts only the part of it that the viewport shows, and the views together hold about a screen of strips, which the budget covers. None of the benchmark's scenarios has such a view.

The graphics ledger grew by 27 MB when the GPU ran the first strip's command buffer. An empty render pass into a 16 by 16 texture at load took 26.4 MB of it at once, and a command queue of two command buffers took the same. This is the render pass pool that [Where the Metal arm's memory goes](#where-the-metal-arms-memory-goes) ties to the GPU driver. Tiles pay none of it, because Core Animation draws them in the render server.

One run of each arm read the parts of the footprint one second into the scroll. The strips arm was 44.7 MB above the tiles.

| Part | Tiles | Strips |
| --- | --- | --- |
| Footprint | 86.2 MB | 130.9 MB |
| Graphics ledger | 0 MB | 30.6 MB |
| Malloc's small regions | 56.3 MB | 64.6 MB |
| Core Animation regions, the tiles' backing stores | 21.1 MB | 8.1 MB |
| Other memory outside the ledger, mostly the shown strips' surfaces | 5.8 MB | 23.8 MB |
| Other dirty memory | 3.0 MB | 3.8 MB |

The heap holds 8.3 MB more. Layout prepares glyph runs only when strips draw, and the glyph bitmap cache keeps up to 4 MB, but this run does not split the 8.3 MB between them. The strips arm keeps one tile, for a code block, as the layer's runs did. Both arms still hold TextKit's layouts, which step 5 takes out of the strips arm.

## Energy of tiles and strips in a chat

A chat that shows its replies in SwiftUI rows ran with tiles and with strips at 7531b260 on the iPhone 17 Pro with iOS 27.0.1, connected to power and at a nominal thermal state (2026-12-24). The runs come from a separate test app that is not in this repository. In the stream, a reply grows to 20 KB of text in 30 seconds, with 20 updates a second. In the fling, eight flings in 12 seconds move about 24,000 points up through a conversation of 24 replies, which is 100,000 points tall. The energy is what the kernel counts for the CPU time of the app's process (`proc_pid_rusage`), so the work of the GPU and of the render server is not in it. A late frame is a refresh of the screen for which the display link did not call the app. Each cell gives two runs, which alternated in the order tiles, strips, strips, tiles.

| Measure | Tiles | Strips |
| --- | --- | --- |
| Energy of the stream | 2.24 J, 2.24 J | 3.11 J, 3.03 J |
| Late frames in the stream | 2, 1 | 0, 1 |
| Longest gap between two frames in the stream | 21.4 ms, 14.3 ms | 11.8 ms, 16.7 ms |
| Cycles of the stream on the fast cores | 0.05 billion, 0.01 billion | 2.29 billion, 1.94 billion |
| Cycles of the stream on the other cores | 27.7 billion, 27.8 billion | 29.1 billion, 29.7 billion |
| Energy of the flings | 232 mJ, 237 mJ | 296 mJ, 296 mJ |
| Late frames in the flings | 11, 10 | 11, 10 |
| Longest gap between two frames in the flings | 25.0 ms, 25.0 ms | 25.0 ms, 25.0 ms |

In these runs, both have about the same number of late frames and no gap over 25 ms, but the strips cost 35% to 39% more energy in the stream and 25% to 28% more in the flings. Two runs of each are a first result, not the five pairs that a budget needs. With the tiles, almost all of the stream runs on the slower cores, where a cycle costs 0.08 nJ. If a cycle costs the strips the same there, one on the fast cores costs about 0.33 nJ, and the fast cores account for 81% to 88% of the difference. The main thread runs 71% to 72% of the cycles on the fast cores, although it runs only about 2% more instructions than with the tiles. The queue that draws the strips has the quality of service `.userInteractive`, like the main thread. Whether a lower one keeps the main thread on the slower cores is an open check.

## Rows sized from documents

From 419ade4 on, the benchmark keeps a `MarkdownDocument` for each message, sizes its rows from the documents and resizes a row in the document's change handler, as [Sizing rows](TextEngine.md#sizing-rows) describes. No cell sizes itself, and no patch fixes the heights. The runs below used 419ade4 on the iPhone 17 Pro with iOS 27.0.1, with the scenarios of the sections above (2026-12-18). Each cell gives two runs of 20 seconds in rotated order.

| Run | Turns over 8.3 ms in scroll-transcript | In fling-transcript | In the reversal | Longest turn |
| --- | --- | --- | --- | --- |
| TextKit | 0, 1 | 0, 0 | 0, 0 | 8.5 ms |
| Strips | 0, 0 | 0, 0 | 0, 0 | 7.5 ms |

The documents of these runs were laid out before each run, so no height changed while they measured, and no frame showed a stale row. One run of each renderer streamed the 318 KB reply and one scrolled the conversation while it laid out. Their heights changed 220 and 201 times, and no frame showed a row at a height other than its document's. No row was stale or still estimated when a run ended. On an iPhone 16 Pro Max simulator with iOS 27.2, the cold scroll without the handler's invalidation counted 1,331 stale row frames and ended with 200 stale rows.

No scroll, fling or reversal with strips showed a visible strip without pixels. The streamed reply counted 71 visible strips without pixels, each counted again in each layout pass that found it so. Streaming had that count before this change. On the simulator, the streamed reply counted 110 such strips in each of three runs at 38816e2 and 72 in each of three runs at 419ade4.

## Table columns

These counts chose the rule for the widths of [table columns](TextEngine.md#table-columns). They come from 2,517 different tables in 216,779 replies of the sources below, which the parser of this repository found (2026-12-22 and 2026-12-23). Core Text measured and wrapped the cells on macOS 27.0.1 in the system font, with a semibold header, code at 0.9 times the text size and 12 points of padding on each side of a cell. The computed widths equal those of `rmd_table_column_widths`.

The browser's rule is the automatic table layout of CSS, which gives each column at least the width of its longest word. The fixed rule gives each column the width of its text between 60 and 300 points with padding, whatever the width of the reply. A narrow column here is one that wraps and is narrower than 5 em. The iPad width is 700 points. The rule with one least width is the chosen one without its limit of 16 em, so a column of a table that scrolls keeps the least width too.

| Rule and setting | Lines of all tables | Tables that scroll | Tables with a narrow column | Tables with a word on several lines |
| --- | --- | --- | --- | --- |
| Browser, 370 points | 54,637 | 922 | 926 | 0 |
| Fixed, 370 points | 30,609 | 2,217 | 0 | 53 |
| One least width, 370 points | 50,227 | 1,413 | 0 | 292 |
| Chosen, 370 points | 37,003 | 1,413 | 0 | 103 |
| Browser, 370 points at the largest text size | 70,601 | 2,389 | 1,622 | 0 |
| Fixed, 370 points at the largest text size | 77,404 | 2,472 | 0 | 1,667 |
| Chosen, 370 points at the largest text size | 63,205 | 2,475 | 0 | 911 |
| Browser, iPad width | 33,232 | 86 | 272 | 0 |
| Fixed, iPad width | 30,609 | 894 | 0 | 53 |
| One least width, iPad width | 33,604 | 202 | 0 | 84 |
| Chosen, iPad width | 31,404 | 202 | 0 | 51 |

Most words on several lines are web addresses, file paths and identifiers, and some are long German, Russian or Swedish words. A least width of 10 em instead of 8 would put fewer words on several lines, but tables with two columns would then scroll on a phone. At the largest text size, a column of 8 em fills the reply, so the limit changes nothing there.

The limit of 16 em comes from the 1,435 tables that scroll at 361 points, the width of a reply on a phone with 16 points on each side. Each row counts 22 points for a line and 16 points of padding. The table's width includes the padding of its cells.

| Limit | Height of these tables | Median height | Median width, as a multiple of the reply's | Rows of more than four lines |
| --- | --- | --- | --- | --- |
| None, one least width | 861,000 points | 388 points | 1.33 | 1,430 |
| 12 em | 651,000 points | 304 points | 1.84 | 346 |
| 16 em, as chosen | 560,000 points | 266 points | 2.13 | 165 |
| The reply's width | 507,000 points | 234 points | 2.30 | 102 |

A column as wide as the reply would hide that the table goes on.

The second comparison streamed each table three characters at a time at 370 points. A column moves sideways when a column before it gets wider or narrower.

| When a column gets wider | Steps in which a column moved sideways | Steps in which the table got shorter | Most lines lost in one step |
| --- | --- | --- | --- |
| At the end of each cell | 6,092 | 5,051 | 63 |
| As soon as the arriving text needs it, with every long word | 19,805 | 329 | 63 |
| As soon as the arriving text needs it, with one least width | 12,458 | 0 | 0 |
| As soon as the arriving text needs it, as chosen | 19,593 | 255 | 20 |

With the chosen rule, each of the 255 steps is the one in which its table starts to scroll. At 361 points, 891 of the tables scroll from the header on and 544 start to scroll later, 485 of them in the first row below the header. That step makes 219 tables shorter, half of them by one line and nine in ten by at most three. Earlier rows wrapped again in 483 of the steps at 370 points.

Of the 2,517 tables, 34 are too long to measure in a frame. The iOS renderer estimated their columns at 370 points while 800 points at the top or at the end of the table showed. This table compares the estimates with the final columns (iOS 27.2 simulator, 2026-12-23).

| Part that shows and text size | Tables with the final columns at once | Largest difference in the width of a column |
| --- | --- | --- |
| Top, standard | 33 | 8 points |
| End, standard | 33 | 8 points |
| Top, largest | 30 | 32 points |
| End, largest | 32 | 24 points |

At the standard size, no row that showed moved up or down when the final columns came, at 361 points or at 370. The 31 tables of fewer than 200 lines then streamed one row at a time at 361 points, with their top on the screen. Once a table was taller than the screen, its columns stayed as they were in 25 of them. They changed once or twice in the other six, and in one of those a row on the screen also moved, by 66 points.

The benchmark's table of 1,000 rows and four columns is wider than an iPhone 17 Pro, so tiles draw it even with Metal on (`-metal 1`). With two columns it fits, and strips draw it. Each number below is the range of three runs of six seconds in a Release build on the iOS 27.2 simulator on an M5 Max Mac that ran other work too (2026-12-23). No run had a hitch or showed a stale strip.

| Run | Time until every message is laid out | Longest busy time of the main thread, CPU | Footprint at the end |
| --- | --- | --- | --- |
| `scroll-long-table`, tiles | 179 to 272 ms | 2.1 to 2.3 ms | 66.2 to 67.9 MB |
| `scroll-long-table`, two columns, strips | 127 to 192 ms | 2.2 to 2.6 ms | 24.2 to 24.4 MB |
| `stream-long-table`, tiles | 213 to 244 ms | 2.1 to 2.4 ms | 57.3 to 58.8 MB |

A streamed update of that table took 0.06 to 0.07 ms of the main thread at the median and at most 0.12 ms.

| Source | Revision | Sample |
| --- | --- | --- |
| [WildChat-4.8M](https://huggingface.co/datasets/allenai/WildChat-4.8M) | `c827c6d`, ODC-BY | 500 windows of 100 conversations spread over all 3,199,860 rows and 500 more over the rows from 2,700,000 on, whose models write more tables. Every assistant turn. |
| [magpie-ultra-v1.0](https://huggingface.co/datasets/argilla/magpie-ultra-v1.0) | `218cd0a`, no license stated | Rows 0 to 24,999, every assistant turn |
| [s1K-claude-3-7-sonnet](https://huggingface.co/datasets/simplescaling/s1K-claude-3-7-sonnet) | `f56202c`, MIT | All 1,000 rows |
| [s1K-1.1](https://huggingface.co/datasets/simplescaling/s1K-1.1) | `96c411f`, MIT | All 1,000 rows |

## Changes shown with their strips

[Frames](TextEngine.md#frames) describes how a view that shows strips shows a change of its reply only together with the strips of the change. The runs below used 10fc999 on the iPhone 17 Pro with iOS 27.0.1 (2026-12-19), against `main` at 5ab4e3a (2026-12-18). Each run lasted 20 seconds. Each scenario ran twice, and `restyle-long` and `stream-long-html` ran three more times, alternating with cb536bb, an earlier revision of this change. In the alternating runs the two revisions measured alike. Rows that name cb536bb come from that revision on the same phone (2026-12-18). The runs of `main` come from that day too. Its three runs of `stream-long-html` alternated with cb536bb.

| Scenario | Revision | Turns over 8.3 ms on `main` | With this change |
| --- | --- | --- | --- |
| `restyle-long` | 10fc999 | 20, 20 | 2, 1, 1, 1, 1 |
| `dark-mode-transcript` | 10fc999 | 19, 19 | 0, 0 |
| `stream-long-html` | 10fc999 | 3, 3, 5 | 1, 11, 1, 3, 7 |
| `stream-long-swiftui` | cb536bb | 1, 0 | 0, 0 |
| `open-long-swiftui` | cb536bb | 1, 0 | 0, 0 |

The other eleven scenarios had none on `main` or at cb536bb, and `stream-long` had none at 10fc999 either. The longest turn of `restyle-long` took 17.1 and 18.3 ms on `main` and 10.4 to 11.3 ms with this change, apart from one turn of 70.8 ms. In `dark-mode-transcript` it took 21.5 and 18.6 ms against 5.6 and 5.7 ms.

The turn of 70.8 ms came in the first run of `restyle-long` and used 8.0 ms of CPU time on the main thread. For the rest of it the thread waited or was not running. It came once and did not come back in the next run or in the six alternating runs. In every other run of either revision, the longest turn used as much CPU time as it lasted, within 0.2 ms.

`stream-long-html` keeps such turns in every build, 3 to 5 per run on `main`, 1 to 11 at 10fc999 and 2 to 5 at cb536bb. Three System Traces of `stream-long-html` at 10fc999 recorded about 22,000 turns of the main run loop. Inside a turn the main thread was blocked for at most 0.04 ms, and each turn over 8.3 ms ran on a CPU for its whole length. These turns are work on the main thread, not waits for a lock, the GPU or a surface. The traced runs had 64 to 73 turns over 8.3 ms each, many more than runs without a trace, so they count no slow turns here.

Profiles on the phone at 307d90d found the work (2026-12-19). In the slow turns, TextKit drew text tiles on the main thread, about 2 ms a tile. Every unit of the HTML block but the last held more than the 2,048 UTF-16 code units that strips then drew. Once the layout job prepared the runs of units of any length, three runs alternating with `main` at 9975aaf had no turn over 8.3 ms, the longest 1.5 to 1.7 ms. The three runs of `main` had 4, 4 and 2, the longest 9.1 to 9.7 ms. Strips then drew those units, so a run waited for strips 237 times instead of 139, with a median wait of 7.3 to 7.4 ms instead of 5.8 to 6.0. New text waited longer than one frame 43, 59 and 59 times against 13, 13 and 11, at most 9.3 ms against 9.0. The peak footprint was 94 to 101 MB against 111 to 112 MB.

No run of this change showed a frame with stale strips. `main` counted visible strips without pixels in each scenario of the table below, five streams and `restyle-long`. It counted a strip again in each layout pass that found it so.

| Scenario | Visible strips without pixels on `main` |
| --- | --- |
| `stream-long` | 75, 75 |
| `stream-long-html` | 75, 73, 79 |
| `stream-long-swiftui` | 36, 36 |
| `stream-scripts` | 98, 98 |
| `stream-table` | 32, 32 |
| `restyle-long` | 22, 22 |

| Scenario | Revision | Waits | Median | Longest | Longer than one frame |
| --- | --- | --- | --- | --- | --- |
| `stream-long` | 10fc999 | 176, 176 | 3.2, 2.8 ms | 6.1, 5.6 ms | 0, 0 |
| `stream-long-swiftui` | cb536bb | 176, 175 | 2.6, 2.8 ms | 5.4, 6.6 ms | 0, 0 |
| `stream-long-html` | 10fc999 | 139 in each run | 6.0, 6.5, 5.9, 5.9, 5.6 ms | 8.7, 26.7, 8.8, 8.7, 8.8 ms | 13, 36, 4, 6, 11 |
| `stream-scripts` | cb536bb | 161, 161 | 3.3, 3.1 ms | 4.9, 4.6 ms | 0, 0 |
| `stream-table` | cb536bb | 104, 103 | 2.9, 2.9 ms | 3.9, 3.4 ms | 0, 0 |
| `restyle-long` | 10fc999 | 20 in each run | 4.4, 4.5, 4.6, 4.4, 4.1 ms | 6.0, 6.5, 6.8, 7.5, 6.5 ms | 0 in each run |
| `dark-mode-transcript` | 10fc999 | 20, 20 | 9.3, 9.8 ms | 10.0, 11.9 ms | 20, 18 |

No wait ended at the limit or because of a scroll, and no run drew tiles in place of strips. At 10fc999, new text waited longer than one frame in 70 of 1,047 waits, all in `stream-long-html`. The run with eleven slow turns had 36 of them and the longest wait, 26.7 ms. No other wait of new text took longer than 8.8 ms. Three earlier runs of `stream-long-html` alternated cb536bb with 523b88f. At 523b88f, a view took each new strip from the cache only in the layout pass that showed the change. Both had a median wait of 5.5 to 5.6 ms. At cb536bb the view waited longer than one frame 1, 2 and 2 times, at most 8.4 ms, and at 523b88f 0, 0 and 2 times, at most 8.5 ms.

A switch to dark mode draws every visible strip again, because the run's memory warning dropped the strips of the other appearance, so it waits up to two frames. On an iPhone 16 Pro Max simulator with iOS 27.2, the render queue spent 0.4 ms of each such strip creating its surface and 0.2 ms encoding it, two strips at a time.

Three captures recorded the phone's screen over USB at about 57 frames a second while `relayout-markers` ran for 60 seconds, one of `main` and two of 10fc999. A script read the marks of every frame in which the app filled the screen. It counted the frames in which a red emoji and the link block below it stood apart, and those in which a code block showed another appearance than the text beside it.

| Phase | Frames apart on `main` | With this change |
| --- | --- | --- |
| Text size switches while scrolling | 0 of 887 | 0 of 887, 0 of 887 |
| A paragraph on screen grows and shrinks | 0 of 871 | 0 of 736, 0 of 617 |
| The last section goes and comes back | 1 of 671 | 0 of 540, 0 of 542 |
| Dark mode beside a code block | 1 of 594 | 0 of 876, 0 of 877 |

In 14 and 13 frames of the dark mode phase, the background behind the reply showed another appearance than the text and the code block. Each run of this change waited 86 times, 7.9 and 7.5 ms at the median and at most 13.3 and 13.1 ms, and 36 and 40 of those waits took longer than one frame. Each also drew tiles twice in place of strips, at the jumps to the bottom and to the top that start two of the phases.

Each section of the reply later got a code block whose code is a green emoji, and the script also measured the top edge of each card and its code against the link block above (iPhone 17 Pro, 2026-12-19). The capture of `main` at 8e123a8 ran with that reply too, from a build of 8e123a8 with the benchmark app of 444adca. On `main` at 8e123a8, the cards took a new text size before the text did, so a card stood apart from the text for the few frames between a switch and its new strips. At 817e4d0, each block keeps the style of its layout, so its card changes with its text. By then the text size phase scrolled down for 1.75 seconds and up for 1.25 seconds of every 3, so 5 of its 14 switches came while the reply scrolled up, and the script also counted the frames where a whole section was missing.

| | `main` at 8e123a8 | 817e4d0 |
| --- | --- | --- |
| Captures | 1 | 2 |
| Text size frames with a card or its code apart | 84 of 886 | 0 of 886, 0 of 877 |
| Text size frames with a section missing | not counted | 0, 0 |
| Frames with a card or its code apart in the other phases | 0 | 0 |
| Dark mode frames with the background ahead of the text | 14 | 14, 13 |
| Tiles drawn in place of strips in each capture | 16 | 16 |
| Turns over 8.3 ms in two runs of `restyle-long` | 1 and 1, of 9.8 and 11.1 ms | none, the longest 6.8 and 7.0 ms |

With the code blocks, 14 of the 16 times that tiles drew in place of strips came while the last section went and came back. The earlier reply drew tiles twice in a whole capture.

Each block of this reply is one unit, and the job lays out the whole reply before the first switch. The capture therefore cannot show text that goes when a view lays out part of a long block during a style job and the visible area moves up. [#199](https://github.com/rorkai/rork-markdown/issues/199) describes that case.

In an earlier session, one run of `fling-reversal` at 523b88f drew tiles twice in place of strips when the fling outran them, with one turn of 11.6 ms. It drew 1,021 strips, against 848 in each of the other three runs of that session, and had neither a wait nor a change of the reply. Five runs of each build on the simulator drew 841 to 3,287 strips on `main` and 841 to 1,200 at 523b88f. Two runs of `main` drew tiles while visible strips were not ready, counted 15 and 11 times, and had one and three turns over 8.3 ms, the longest of 15.5 ms. One run at 523b88f drew tiles once, with no turn over 8.3 ms. Why the number of strips varies from run to run is not known.

Five alternating pairs of `restyle-long` at cb536bb ran for 15 seconds with tiles and with strips, with the footprint and the peak read as in [Footprint on the phone](#footprint-on-the-phone). Each cell gives the median and, in parentheses, the range.

| Tiles at the end | Strips at the end | Strips above tiles | Tiles peak | Strips peak | Peak above tiles |
| --- | --- | --- | --- | --- | --- |
| 83.7 MB (82.3 to 84.0) | 130.6 MB (127.6 to 133.0) | 46.5 MB (45.3 to 49.5) | 145.6 MB (145.0 to 153.6) | 201.3 MB (200.9 to 204.8) | 55.8 MB (47.4 to 57.3) |

The strips miss the bar of 40 MB, by 6.5 MB at the end and 15.8 MB at the peak. At 523b88f, before the new strips waited in hidden layers, the same pairs peaked at 200.8 MB (200.5 to 202.7), 58.1 MB above tiles. In the runs of `restyle-long` above, the strips of `main` peaked at 214.8 and 213.8 MB, those of 10fc999 at 200.5 to 204.1 MB and those of cb536bb at 202.8 to 204.3 MB. Keeping the earlier strips through a change did not raise the peak. [Open decisions](TextEngine.md#open-decisions) keeps the miss with step 5.

## Footprint on the phone

Two runs of five alternating pairs scrolled the 318 KB reply for 15 seconds with tiles and with the Metal layer, on the iPhone 17 Pro with iOS 27.0.1 (2026-12-16). Each run read the footprint and the peak from the kernel's footprint ledger when the scroll ended. A megabyte in this section is 1,048,576 bytes. Every run held 120 frames a second without a hitch. The layer of `main` changed the size of its drawables once in four of its five runs, and the smaller layer never did. The first run is `main` at 2b84d66, whose layer covered 498 by 1,536 points. In the second, the layer covered 370 by 1,311 points. That build also kept the full height at the ends of a reply, where the layer now covers only the reply's part, as [Drawing on iOS](TextEngine.md#drawing-on-ios) describes. In two runs of the current layer on the phone, one started at 370 by 1,311 points, and the other started at 370 by 1,280 and changed its drawables once to 1,311 points as the scroll left the reply's top (2026-12-17). Each cell gives the median and, in parentheses, the range. The columns above the tiles compare the runs of each pair.

| Run | Tiles at the end | Metal at the end | Metal above tiles | Tiles peak | Metal peak | Peak above tiles |
| --- | --- | --- | --- | --- | --- | --- |
| `main` at 2b84d66 | 80.6 MB (80.0 to 81.1) | 164.2 MB (163.9 to 164.7) | 83.6 MB (83.2 to 84.3) | 97.0 MB (95.3 to 97.2) | 181.5 MB (168.1 to 181.9) | 84.5 MB (72.5 to 86.6) |
| Layer of 370 by 1,311 points | 80.6 MB (80.4 to 80.9) | 142.3 MB (135.2 to 143.0) | 61.7 MB (54.8 to 62.5) | 96.7 MB (95.0 to 97.0) | 146.5 MB (146.5 to 146.6) | 49.8 MB (49.5 to 51.6) |

Both runs miss the bar. With the smaller layer, the Metal arm still ends 21.7 MB over the 40 MB that the budget allows. Both runs are preliminary, because both arms hold TextKit's layouts and the Metal arm drops them at step 5 for every unit that the layer draws.

The second run also broke its footprint at the end into parts. The drawables are three surfaces of 4 bytes a pixel. The tiles are those that hold contents, also at 4 bytes a pixel. The TextKit layouts are the estimate that each layout gives of the memory it keeps. The rest is the median footprint minus the other parts.

| Part | Tiles | Metal |
| --- | --- | --- |
| Drawables | 0 MB | 50.0 MB |
| Atlas and vertex buffers | 0 MB | 0.9 MB |
| Tiles | 24.0 MB | 8.0 MB |
| TextKit layouts of the 318 KB reply | 29.8 MB | 29.8 MB |
| The rest of the process | 26.8 MB | 53.6 MB |

The rest of the Metal arm is 26.8 MB larger. This table counts three drawables. In the single run that [Where the Metal arm's memory goes](#where-the-metal-arms-memory-goes) describes, only two drawable surfaces were mapped when the scroll ended. The graphics ledger held 29.4 MB that this table puts in the rest, and the probe in that section ties 25.7 to 26.1 MB of it to the GPU driver. The smaller layer saved 28.8 MB of drawables in this table, but the gap shrank by 21.9 MB at the end. In that run, the two mapped surfaces explain most of the difference.

Why `main`'s tiles ended at 80.6 MB, while the prototype's tile mode at a042c03 ended at 116.6 to 117.1 MB, is not known. Pairs of the two builds would show it.

### Where the Metal arm's memory goes

A capture on the same phone split the footprint by kind of memory (iOS 27.0.1, 2026-12-16). At the end of each run, the benchmark walked its virtual memory regions with `vm_region_recurse_64`, the data that VM Tracker shows, and added up the dirty and compressed memory of each region tag. It also read the kernel's graphics ledger from `TASK_VM_INFO`, which counts the GPU memory that the process owns, whether it maps it or not ([xnu's `vm_map.c`](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/vm/vm_map.c), read 2026-12-17). The capture ran each arm once with the layer of 370 by 1,311 points, and the Metal arm once more on `main` at 2b84d66. Its Metal arm ended at 134.5 MB, below the 135.2 to 143.0 MB of the paired runs. Its split is therefore a hypothesis for where the paired medians' memory goes, not a measurement of them.

| Part | Tiles | Metal | Metal on `main` |
| --- | --- | --- | --- |
| Footprint at the end | 81.3 MB | 134.5 MB | 156.6 MB |
| Malloc, which holds the TextKit layouts | 53.5 MB | 53.8 MB | 54.4 MB |
| IOSurface regions, which are the drawables | 0 MB | 34.2 MB | 53.9 MB |
| Graphics ledger, GPU memory that the process owns | 0 MB | 29.4 MB | 29.4 MB |
| IOAccelerator regions, the buffers that Metal maps | 0 MB | 4.1 MB | 4.1 MB |
| Core Animation regions, the tiles' backing stores | 23.8 MB | 8.2 MB | 8.2 MB |
| Other regions | 2.7 MB | 2.9 MB | 2.8 MB |
| Not attributed | 1.3 MB | 1.9 MB | 3.8 MB |

In this pair the Metal arm ends 53.2 MB above the tiles. The drawables add 34.2 MB, the graphics ledger 29.4 MB and Metal's mapped buffers 4.1 MB. The ledger can hold those mapped buffers too, so the table may count part of them twice. The tiles that the layer replaces give back 15.6 MB of backing stores, and the heap grows by 0.3 MB.

In this capture, each build had two IOSurface regions of a drawable's size mapped when its run ended, 53.9 MB on `main` and 34.2 MB with the smaller layer. The walk does not show whether a third drawable existed unmapped. The two surfaces of the smaller layer took 19.7 MB less at the end, not the 28.8 MB that three drawables would save, and the heap and the unattributed memory make up the rest of the 22.1 MB between the two Metal runs. At the peak the gap shrank by 34.7 MB, and this capture does not show what the peak holds.

The Metal arm's Core Animation regions hold one tile of 487 by 478 points at 3x and two of the benchmark's labels (2026-12-17). At 4 bytes a pixel, the tile's contents take 7.99 MB and each label's 0.33 MB, which is more than the 8.2 MB of dirty memory that the regions count. The tile draws the text of a code block, which is 487 points wide and scrolls sideways inside a card as wide as the 370-point view. The text layer does not draw a card's text today, because the card scrolls and clips that text itself. The card keeps this tile through step 3, and step 4 draws the whole card in the text layer, as [Code blocks](TextEngine.md#code-blocks) describes.

The graphics ledger holds the same 29.4 MB on both builds, so it does not depend on the layer's size. The tiles arm never creates the renderer and has none of it. A second capture read the ledger after each step of creating the renderer (2026-12-17).

| Step | Graphics ledger |
| --- | --- |
| Before the device | 0 MB |
| Device | 0.02 MB |
| Command queue | 0.08 MB |
| Library, both pipelines, the depth stencil state and the atlas | 0.08 MB |
| First atlas page | 0.09 MB |
| First drawable | 0.27 MB |
| First vertex buffer | 0.84 MB |
| First command buffer completed | 28.84 MB |
| End of the scroll | 29.38 MB |

A probe app with only a Metal device and a command queue showed that the GPU driver, not the renderer, keeps that memory (2026-12-17). Each launch submitted one kind of work twice and read the ledger before the first command buffer, after each one completed, and 2 seconds later.

| Work in each command buffer | Before | After the first | After the second | 2 seconds later |
| --- | --- | --- | --- | --- |
| Clear a 64 by 64 drawable | 0.70 MB | 26.41 MB | 26.41 MB | 0.78 MB |
| Clear a 2,048 by 2,048 drawable | 0.70 MB | 26.81 MB | 26.81 MB | 0.78 MB |
| Clear a 64 by 64 texture | 0.70 MB | 26.44 MB | 26.44 MB | 0.78 MB |
| Draw a triangle into a 64 by 64 drawable | 0.77 MB | 26.50 MB | 26.50 MB | 0.88 MB |
| Dispatch one compute threadgroup | 0.22 MB | 17.70 MB | 17.70 MB | 0.44 MB |
| Fill a buffer with a blit | 0.22 MB | 17.75 MB | 17.75 MB | 0.44 MB |
| No encoder | 0.11 MB | 0.11 MB | 0.11 MB | 0.08 MB |

The first render pass of a process adds 25.7 MB with the small target and 26.1 MB with the large one, so the cost barely depends on the target's size. The first compute or blit pass adds 17.5 MB. A second command buffer adds nothing. The probe released its command queue after the second command buffer, and the memory was back within 2 seconds. The renderer's first frame adds 28.0 MB, about 2 MB more than the probe, and this capture does not split that difference.

Two outside reports measured the same driver memory on Macs. In [an issue of December 5, 2026](https://github.com/anomalyco/rune/issues/3806), the first render pass of a process reserved 25 regions of 2 MiB, and the first blit encoder reserved 20 more in a separate pool. In that report's own probe, shared textures written with `replace(region:)` and clears through the load action never allocated the blit pool. In [a pull request of December 9, 2026](https://github.com/Gaurav-Gosain/mygo/pull/10), the render pass pool stayed as long as a command queue of the process lived. After the GPU went idle, the driver gave it back in steps over 5 to 20 seconds, and releasing the queue gave it back within a second. The [Asahi Linux notes on the Apple GPU](https://asahilinux.org/docs/hw/soc/agx/) describe a heap that the kernel allocates for the tiler's vertex and primitive data (read 2026-12-17). That heap is a likely owner of the render pass pool. A compute or blit pass does not use the tiler. On a Mac, the first report found its pool in addition to the render pass pool, but the phone probe ran each kind of work alone, so it does not show whether the two pools add up on the phone.

The renderer never opens a blit encoder. Each frame encodes one render pass and clears its drawable through the load action. The atlas pages are shared textures that `replace(region:)` writes, and eviction drops whole pages without copying them. The CPU fills the vertex buffers, which are shared buffers too. The renderer keeps one command queue for the life of the process. Unlike the second report, the phone does not keep the render pass pool for as long as that queue lives.

The footprint while the reply scrolls includes this memory, so the bar counts it. When a reply comes to rest, the layer stops drawing and the driver gives the memory back while the renderer's queue lives. In five runs on the phone, the graphics ledger read 29.4 MB one second after the scroll stopped and 3.1 MB one second later (2026-12-17). The drop of 26.3 MB matches the probe's first render pass, and it came back without releasing the queue.

After the release, the next draw waits longer for the GPU. On the phone, the first redraw of a scroll that began after 3 seconds at rest waited 2.5 to 3.3 ms at the median until the GPU completed it. If the layer drew once at the touch that began the scroll, the wait fell to 1.3 to 1.5 ms. An empty render pass that cleared a 64 by 64 texture at the touch did not shorten the wait, and neither did a blit (2026-12-17). These runs therefore do not show which part of the draw the GPU prepares again.

The path to the bar is a projection, not a measurement, and it covers step 7, where the bar is judged. It compares the layer with the `main` of these runs, which holds TextKit's layouts. From step 6 on, `main` holds the core's layouts too, as the renderer does, so the runs in [Strips on the phone](#strips-on-the-phone), whose two arms hold the same layouts, are closer to the final comparison. Three changes before then move the 61.7 MB gap of the second run.

- Step 4 draws code cards in the surface's text layer, as [Code blocks](TextEngine.md#code-blocks) describes. At rest and while the reply scrolls vertically, that takes the card's 8.0 MB tile out without drawables of its own. While a card scrolls sideways, tiles of its visible rows draw it.
- Step 5 takes TextKit's 29.8 MB of layouts out for every unit that the layer draws, when selection, hit testing and VoiceOver move to the core's geometry. Step 6 deletes the rest.
- The core's layouts take their place. The memory budget caps them at a third of the 29.8 MB, 9.9 MB, and the cap is a limit, not an estimate.

At the whole cap, the gap ends at 33.8 MB, within the bar. A margin only on the side that the scroll moves toward would lower it further. It saves a sixth of the drawables, about 5.7 MB with the two drawable surfaces that the capture found mapped at the end, or 8.3 MB if all three hold memory. It also changes when the layer draws again, because with no margin behind the scroll, the layer has to draw again whenever the scroll reverses.

| Margin | Projected gap at step 7 |
| --- | --- |
| On both sides, as today | 33.8 MB |
| Only ahead of the scroll, with two drawable surfaces mapped | 28.1 MB |
| Only ahead of the scroll, with all three holding memory | 25.5 MB |

The phone runs before step 7 decide whether the bar needs the margin change.

## Color atlas

A test on the iOS 27.2 simulator laid out replies at the largest accessibility text size, where body text is 53 points, and looked for the stretch of each reply with the most color glyphs (2026-12-17). The stretch was as tall as the layer on each device, which covers the visible area and a quarter of its height above and below. It reached 1.5 times the body size further at each end, so that glyphs on lines cut by an edge counted. The renderer drew that stretch three times into a texture of the layer's size, and the test waited for each frame to complete. Color pages take 1 MB each.

| Reply | iPhone 17 Pro, 370 by 1,311 points at 3x | iPhone 17 Pro Max, 408 by 1,434 points at 3x | 13-inch iPad Pro, 1,000 by 2,064 points at 2x |
| --- | --- | --- | --- |
| Drawable | 16.7 MB | 20.1 MB | 31.5 MB |
| Each emoji with emoji presentation from U+1F300 to U+1FAFF once, in one paragraph | 144 glyphs, 13.3 MB of bitmaps in 19 pages | 182 glyphs, 16.7 MB in 24 pages | 597 glyphs, 24.8 MB in 37 pages |
| The same with a space after each emoji | 118 glyphs, 10.6 MB in 15 pages | 154 glyphs, 13.8 MB in 20 pages | 502 glyphs, 20.7 MB in 31 pages |
| A list with an emoji in each item, and after each list a paragraph with a family, flags, skin tones and keycaps | 15 glyphs, 1.3 MB in 2 pages | 16 glyphs, 1.3 MB in 2 pages | 25 glyphs, 1.0 MB in 2 pages |

Every glyph in the first two replies is a distinct emoji, so a reply that repeats emoji or puts words between them needs fewer pages. A dense frame at the largest text size therefore needs 19 to 37 color pages, two to five times the color budget. With the fixed bound of 8 MB that `main` had, each later frame of the densest reply evicted 11 to 29 pages and rasterized their glyphs again. The atlas now keeps every page that frames keep drawing from, so no frame evicted a page.

The pages hold more than the bitmaps. The atlas fills each page in rows, and a bitmap goes into a row that is at most a third taller than the bitmap. Space stays empty above shorter bitmaps, at the end of each row and below the last row that fits. In the first two replies that left 29 to 33 percent of the pages' area empty, which is why 13.3 MB of bitmaps needed 19 pages. The renderer places glyphs in the order of the text, so the counts above come out the same in every run.

### Emoji off the pixel grid

The atlas keys a color glyph's bitmap by the fraction of a pixel that its line starts at, in steps of 1/2³¹, because Core Graphics resamples an emoji's image for that fraction, as the [checks](#checks) record. A test on the iOS 27.2 simulator laid out replies with 1,000 Apple Color Emoji at 17 points, drew their strips from the top at 3x through an atlas with the default budgets, and did the same with one bitmap for each glyph (2026-12-19). The worst screen is the stretch of 874 points with the most bitmaps.

| Reply | Bitmaps | Color pages | With one bitmap for each glyph | Worst screen |
| --- | --- | --- | --- | --- |
| 1,000 one-line paragraphs with the same emoji | 1 | 1 MB | 1 MB | 1 bitmap |
| 1,000 lines with the same emoji, in paragraphs of 50 lines | 51 | 2 MB | 1 MB | 39 bitmaps, 0.7 MB |
| 1,000 lines with 100 different emoji, in paragraphs of 50 lines | 102 | 2 MB | 2 MB | 39 bitmaps, 0.7 MB |
| 250 lines of four emoji out of 100, in paragraphs of 10 lines | 200 | 5 MB | 3 MB | 152 bitmaps, 2.5 MB |
| 250 lines of four emoji out of 100, in one paragraph | 1,000 | 23 MB | 3 MB | 156 bitmaps, 2.6 MB |

The one-line paragraphs all started at the same fraction, so only an emoji that repeats on many lines of one paragraph takes more bitmaps. The last reply kept 23 MB of color pages, almost three times the color budget, until 110 more strips drew, because a page leaves only after 120 strips that do not draw from it. That reply also rasterized 1,000 bitmaps where one for each glyph would take 100. Each took 0.35 to 0.6 ms on the render queue in the simulator's test build, and filling the atlas for the whole reply took 418 ms where one bitmap for each glyph took 41 ms, spread over its 45 strips.

A coarser step saves no bitmaps until a quarter of a pixel, and it leaves emoji further from TextKit. The test placed 334 emoji of the last reply with bitmaps at each step and compared them with `CTFontDrawGlyphs` drawing from the line's origin.

| Step | Bitmaps for the last reply | Emoji that differ, of 334 | Largest difference |
| --- | --- | --- | --- |
| 1/2³¹, with a fraction exactly on a step kept apart | 1,000 | None | None |
| 1/256 | 1,000 | 1 | 1 level |
| 1/64 | 1,000 | 103 | 2 levels |
| 1/16 | 1,000 | 129 | 12 levels |
| 1/4 | 400 | 326 | 57 levels |
| One bitmap for each glyph | 100 | 297 | 239 levels |

The emoji of these replies are 17 points. In headings at the largest accessibility text size and a scale of 3, steps of 1/256 left 66 of 200 emoji at 56 points and 169 of 200 at 58 points different, by up to 48 levels, and steps of 1/2³¹ left none.

## Atlas page age

A build of the benchmark app at fc1d8a0 logged, for each page that a strip drew from, how many strips had drawn since a strip last drew from that page. A page counts as drawn from again whenever a later strip draws from it, including the first strip after a measurement of ink created it. It also logged the most pages the atlas held and the bitmaps that the render queue rasterized. Each run launched the app on its own, and these counters cover the whole launch, including the atlas's first fill and the first second that the benchmark's strip and hitch statistics leave out. The build ran in Release on the iPhone 17 Pro simulator with iOS 27.2 on a Mac (2026-12-19). Each run lasted 20 seconds, or until its stream ended. A megabyte in this section is 1,048,576 bytes.

| Run | Strips | Pages drawn from again | Longest gap in strips | Most gray pages |
| --- | --- | --- | --- | --- |
| Scroll through the conversation | 365 | 519 | 24 | 0.75 MB |
| Fling through the conversation | 323 | 462 | 24 | 0.75 MB |
| Fling reversal | 888 | 1,461 | 33 | 0.75 MB |
| Scroll through the 318 KB reply | 336 | 549 | 22 | 0.75 MB |
| The 318 KB reply restyled while it scrolls | 671 | 1,115 | 47 | 1.25 MB |
| The 318 KB reply streamed | 356 | 609 | 82 | 0.75 MB |
| Japanese and Burmese streamed | 428 | 773 | 3 | 0.5 MB |
| Light and dark mode switched | 126 | 126 | 1 | 0.25 MB |

None of these runs drew a color glyph or went over a budget, so no page left the atlas and the age limit never applied.

Three replies built to fill the atlas do go over a budget. The emoji reply is the last one of [Emoji off the pixel grid](#emoji-off-the-pixel-grid), 250 lines of four emoji in one paragraph. The distinct emoji reply has 40 paragraphs of 108 emoji, taken in turn from those with emoji presentation between U+1F300 and U+1FAFF. The Chinese reply has 500 paragraphs of 200 characters picked at random from the 6,000 that start at U+4E00, 100,000 characters in all. Each reply was scrolled at 2,400 points a second, down to its end and back up, for at most 20 seconds. Both emoji replies made the round trip in under 5 seconds, and the Chinese reply went down for all 20 seconds, about 50,000 points, without coming back. Each reply also took the place of both long replies that the fling reversal puts among its 40 messages. The same build read the age limit at launch and ran each at 120, 32, 16, 8 and 0 strips. Each cell is one run. A second run of the same matrix gave counts of bitmaps within 4% of these, but the times are single samples, not the five alternating pairs that [Testing.md](Testing.md#benchmarks) asks for. Each cell gives the largest size of the pages that went over their budget, color for the emoji and gray for the Chinese reply, then the bitmaps that the render queue rasterized and the time they took.

| Run | 120 strips | 32 strips | 16 strips | 8 strips | 0 strips |
| --- | --- | --- | --- | --- | --- |
| Emoji reply scrolled | 23 MB, 1,019 in 76 ms | 19 MB, 1,328 in 87 ms | 12 MB, 1,459 in 115 ms | 9 MB, 1,459 in 99 ms | 9 MB, 1,459 in 102 ms |
| Emoji reply in the fling reversal | 23 MB, 2,165 in 166 ms | 21 MB, 8,867 in 567 ms | 13 MB, 9,694 in 658 ms | 9 MB, 9,708 in 543 ms | 9 MB, 9,756 in 531 ms |
| Distinct emoji scrolled | 24 MB, 1,107 in 70 ms | 23 MB, 1,107 in 65 ms | 24 MB, 1,413 in 86 ms | 21 MB, 6,137 in 460 ms | 11 MB, 6,314 in 460 ms |
| Distinct emoji in the fling reversal | 23 MB, 1,592 in 97 ms | 23 MB, 9,841 in 672 ms | 24 MB, 16,602 in 922 ms | 23 MB, 36,822 in 2,284 ms | 12 MB, 44,529 in 1,930 ms |
| Chinese reply scrolled | 16 MB, 5,999 in 457 ms | 16 MB, 5,999 in 497 ms | 16 MB, 5,999 in 521 ms | 16 MB, 5,999 in 519 ms | 4.5 MB, 39,222 in 2,465 ms |
| Chinese reply in the fling reversal | 16 MB, 6,106 in 487 ms | 16.25 MB, 13,502 in 859 ms | 16.25 MB, 17,512 in 1,083 ms | 15.5 MB, 32,555 in 2,014 ms | 4.75 MB, 101,392 in 5,668 ms |

At the limit of 120 strips, the emoji reply holds 23 MB of color pages against the budget of 8 MB, and the Chinese reply holds 16 MB of gray pages against the budget of 4 MB. In the test of [Emoji off the pixel grid](#emoji-off-the-pixel-grid), the emoji reply's 1,000 bitmaps took 16.2 MB, so 30% of its pages' area stays empty, which is what tighter packing in the pages could take. A lower limit brings the emoji reply's peak down to 9 MB. The distinct emoji and the Chinese reply peaked within 3 MB of their peaks at 120 strips down to a limit of 8, and at 28% to 52% of them at 0. A strip that draws again needs each of its bitmaps that left the atlas rasterized again, unless the strip cache still holds the strip. Over the whole fling reversal, limits of 32 strips or fewer rasterized 4 to 4.5 times as many bitmaps in all for the emoji reply, 6 to 28 times as many for the distinct emoji and 2 to 17 times as many for the Chinese reply. The Chinese reply's scroll, which only went down, rasterized 6.5 times as many at 0 strips too. On its way down, the Chinese reply draws from each gray page again within 4 strips, so in that scroll only the limit of 0 brought its pages down. At 8 and 0 strips, the distinct emoji in the fling reversal also fell back to tiles in 1 and 3 layout passes and hitched for 2.5 and 4.8 ms a second. At 0 strips the Chinese reply fell back in 12 layout passes and hitched for 19.3 ms a second, and at 32 strips it hitched for 0.8 ms a second. Only replies like these went over a budget, and at every lower limit the runs over them rasterized more bitmaps in all, which costs the render queue time and works against drawing without slow frames. The limit therefore stays at 120 strips. All the timings come from the simulator on a Mac, and no phone ran these replies.

A memory warning or a move to the background brings the atlas down to its budgets at any limit. Before strips drew emoji, a block that held one kept its tiles, so a build for this measurement alone let such blocks draw from runs. In it, 40 paragraphs of 108 distinct emoji held 19 MB of color pages, and a memory warning brought them to 8.0 MB, as a move to the background did in another run (iOS 26.1 simulator, 2026-12-17).

## Memory of a laid-out reply

Each layout estimates the bytes that it keeps in `retainedBytes`, and the memory of a reply is the sum over its layouts. The runs of the core laid out the replies 370 points wide at the standard text size. A megabyte in this section is 1,048,576 bytes.

The 318 KB reply of the bar is the one that `scroll-long` shows, 318,000 UTF-16 code units from `BenchmarkDocuments.longReply()`, and not `mixed`. The last estimate for TextKit's layouts of it is 29.8 MB, from the [footprint runs](#footprint-on-the-phone) on an iPhone 17 Pro (2026-12-16). A third of it is the bar of 9.9 MB. The core misses it today. It keeps 16.1 MB for the same reply on the iOS 27.2 simulator, of which 3.7 MB are the rows of its tables (2026-12-25). Malloc counted 16.3 MB.

The tables reply is the 349 KB of release notes that `open-tables-swiftui` opens, and no run estimated TextKit's layouts of it. A run on the same phone gave 8.5 MB for `table-1000` (2026-12-21), but each row was still one paragraph with tabs then, and the cells have layouts of their own since 2026-12-22. That number is therefore no bar for a table in columns. The core keeps 57.2 MB for the tables reply and 11.4 MB for `table-1000`, on the same day and the same simulator. Malloc counted 60.8 and 12.2 MB, so the estimate for tables is 6 to 7% low.

No run estimated TextKit's layouts of a CJK reply either. [Layout against TextKit](#layout-against-textkit) only gives what the estimate comes to for the text of Chinese replies.

## Layout against TextKit

The core and TextKit 2 laid out the same replies in the same build on an Apple M5 Max (2026-12-22). The rows with a time or a footprint for both come from the benchmark app on the iOS 27.2 simulator, where TextKit still laid out the tables, the code blocks and the images in both runs. The other rows come from a program that calls only the layout crate, with the simulator's fonts. No phone ran them yet, and the font setup budget is not measured.

| Measurement | TextKit 2 | Core |
| --- | --- | --- |
| `mixed.md`, a 318 KB reply, layout of the whole reply | 302 ms | 254 ms |
| `mixed.md`, layout of its first 800 points | 3.6 to 5.0 ms | 2.9 to 3.8 ms |
| `paragraph.md`, one paragraph of 64 KB | 72 to 84 ms | 68 to 76 ms |
| Footprint after the finished 318 KB reply opens | 74.4 to 74.7 MB | 56.3 to 57.3 MB |
| Footprint after a scroll through that reply, and its peak | 80.1 to 80.6 MB, 89.1 to 89.6 MB | 59.7 to 60.0 MB, 69.0 to 69.3 MB |
| Memory that the text of `mixed.md` keeps, 254,956 characters | More than 15 MB by the library's estimate | 3.1 MB of display lists |
| Memory that the text of 372 Chinese replies keeps, 111,292 characters in 319 KB | More than 5 MB by the same estimate | 2.7 MB of display lists |
| Memory that the text of the 1,000 rows of `table-1000.md` keeps | Not estimated | 0.8 MB of display lists |
| Time to free the display lists of `mixed.md` | Not measured | 0.1 ms |
| 1,000 paragraphs that need a fallback font, 177,292 characters, on 1 thread and on 18 | Not measured | 117 ms and 20 ms at the median, with 11 to 14% more CPU time on 18 |
| Size added to a stripped app | None | 1.9 MB of the 2.5 MB that the core takes, as [Testing.md](Testing.md) breaks down |

The machine was busy with other work. Over five runs of the benchmark, whose times grew about twofold with the load, the core took 81% to 85% of TextKit's time for the whole of `mixed.md`. The time for the whole of `mixed.md` in the table comes from an earlier run on a quieter machine. The app also prepares what drawing reads, which the layout crate alone does not. By itself, the crate laid out `mixed.md` in 77 ms and the Chinese replies in 74 ms on one core.

The last run that timed both engines used the commit that gave the core the code blocks, 81c78c8f, on the same machine and simulator (2026-12-25). `core-layout` laid out each whole document with both engines in three runs. The machine was busy again, so the table gives the times of the quietest run, and what the core took of TextKit's time in each of the three.

| Document | TextKit 2 | Core | Core's share of TextKit's time |
| --- | --- | --- | --- |
| `mixed`, 318 KB | 356 ms | 265 ms | 60%, 65% and 74% |
| `table-1000`, a table of 1,000 rows | 195 ms | 96 ms | 45%, 51% and 49% |
| `code-2000`, a code block of 2,000 lines | 59 ms | 29 ms | 49%, 51% and 49% |
| `paragraph`, one paragraph of 64 KB | 48 ms | 45 ms | 103%, 94% and 94% |

So the core met the layout budget of that time on the simulator, for the 318 KB reply and for the table. An older run timed both engines on an iPhone 17 Pro. The core took 166 ms for the whole of `math`, a reply of 318 KB with formulas, which both engines laid out as source text, and TextKit 2 took 320 ms (2026-12-21). The core did not lay out code blocks and tables yet, so that run says nothing about them. The library has no TextKit layout anymore, so later changes compare with the release before them. Releases up to 0.1.0-beta.4 give a time for each engine, and only the core's counts.

The advances, the fallback fonts and the pixels of both engines are compared in [Checks](#checks) and [Pixel matrix](#pixel-matrix).
