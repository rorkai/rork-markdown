# Display list format

The core's text layout describes each laid-out paragraph as a display list, which a platform renderer draws and which the core's geometry queries read. This document specifies version 1.0 of that format. The reader and the writer in `crates/rork-markdown-layout` implement it, and so does the reader `LineGroup` in the Swift package. The cases in `fixtures/display-lists` let a reader in another language check itself against them.

Version 1.0 is a draft until the library's first release, and until then it changes without a new version number. From that release on, a change to the meaning of any byte changes the version, as [Versions](#versions) describes.

## The model

A paragraph is any unit of text that the core lays out on its own, such as a heading, a list item's paragraph or a stretch of lines of a long code block. Its display list is a sequence of line groups. A line group is one byte buffer that holds up to 32 consecutive lines of the paragraph, with their glyph runs, glyphs and decorations. A line group never changes once the core builds it. When the core lays out a paragraph again, the new display list keeps the line groups before the first line that changed and builds new ones from there, so a renderer can keep what it built for a line group for as long as it holds that line group.

A line group holds at most 4,096 glyphs. A line with more glyphs, such as a long line of code, continues into the next line group. The line then has an entry in each line group it reaches. Each entry has the line's top, height and baseline, and the text range, ink and edges of the part of the line that its runs hold. The header's flags say which ends continue.

Positions are 32-bit floats in points. The origin is the paragraph's top left corner, x grows to the right and y grows down. A text range counts UTF-16 code units of the paragraph's rendered text from the start of the paragraph, from its start up to but not including its end.

A line's runs are in visual order, from left to right, and so are the glyphs of each run, whatever the run's direction. A renderer draws the arrays in the order they lie and never reorders anything. A run's text range is in logical order, so the clusters of the glyphs in a right-to-left run count down.

A glyph's origin is the run's x plus the glyph's x, on the line's baseline. A run whose flags say so also has a vertical offset for each glyph, which moves the glyph down from the baseline, or up when it is negative.

A run names its font instance and its text style by index. Font instance 3 is the fourth font instance that the core's shared font state registered, and the platform keeps the font handle for each index. Text style 2 is the third text style of the theme that the platform gave the core, which names the color role of the run's glyphs. A rectangle names its color role by index into the theme's color roles. The platform resolves each color role to a color when it draws, so a change of appearance needs no new display list.

## Layout

Every integer is unsigned and little-endian, and every float is an IEEE 754 32-bit float, little-endian. Every field sits at a fixed offset with a fixed width. Each array starts at an offset that is a multiple of 4, and each entry's length is a multiple of 4, so a reader on a little-endian machine may bind the bytes of an array to a matching structure where the buffer starts on a 4-byte boundary. Offsets in the tables count bytes from the start of the entry.

A line group starts with a header. Five arrays follow it in this order, with no gap between them.

1. Lines, 48 bytes each.
2. Runs, 32 bytes each.
3. Glyphs, 8 bytes each.
4. Vertical offsets, 4 bytes each.
5. Rectangles, 20 bytes each.

### Header

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The magic number, which is the bytes `RMDL` |
| 4 | 2 | The major version, which is 1 |
| 6 | 2 | The minor version, which is 0 |
| 8 | 4 | The length of the header, at least 48 and a multiple of 4 |
| 12 | 4 | The length of the line group |
| 16 | 4 | The number of lines, at most 32 |
| 20 | 4 | The number of runs |
| 24 | 4 | The number of glyphs, at most 4,096 |
| 28 | 4 | The number of vertical offsets |
| 32 | 4 | The number of rectangles |
| 36 | 4 | Flags |
| 40 | 4 | The top of the line group, a float |
| 44 | 4 | The bottom of the line group, a float |

The length of the line group is the length of the header plus, for each array, its count from the header times the length of its entries.

Flag bit 0 means that the first line continues the last line of the previous line group. Flag bit 1 means that the last line continues into the next line group. The other bits are 0.

The top lies at or above the top of every line's box and ink and of every rectangle, and the bottom lies at or below their bottoms, so a renderer can skip a line group that lies outside the area it draws. A writer gives the smallest top and the largest bottom, and 0 for both in a line group without lines or rectangles.

### Lines

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The top of the line box |
| 4 | 4 | The height of the line box, at least 0 |
| 8 | 4 | The baseline |
| 12 | 4 | The top of the line's ink |
| 16 | 4 | The bottom of the line's ink |
| 20 | 4 | The left edge of the line's content |
| 24 | 4 | The right edge of the line's content |
| 28 | 4 | The start of the line's text range |
| 32 | 4 | The length of the line's text range |
| 36 | 4 | The index of the line's first run |
| 40 | 4 | The number of the line's runs |
| 44 | 1 | The paragraph's direction, 0 for left to right and 1 for right to left |
| 45 | 3 | Reserved, 0 |

The first seven fields are floats. The ink is what the line's glyphs cover, which can reach above or below the line box in scripts such as Burmese. The content's edges leave out the whitespace at the line's logical end, so a host can fit a bubble to the widest line. A line without glyphs has no runs, its ink top and bottom equal its top, and its edges both lie where its text would start.

A line's runs follow the previous line's runs, so the lines of a line group cover the runs in order. A line's text range starts at or after the end of the previous line's range.

### Runs

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The index of the font instance |
| 2 | 2 | The index of the text style |
| 4 | 1 | The bidi level, at most 126 |
| 5 | 1 | Flags |
| 6 | 2 | The length of the run's text range, at least 1 |
| 8 | 4 | The x of the run's left edge, a float |
| 12 | 4 | The run's advance, a float |
| 16 | 4 | The start of the run's text range |
| 20 | 4 | The index of the run's first glyph |
| 24 | 4 | The number of the run's glyphs, at least 1 |
| 28 | 4 | The index of the run's first vertical offset |

An even bidi level means left to right and an odd one right to left, as UAX #9 defines them. Explicit embeddings reach at most level 125, and rule I2 can raise a resolved level to 126. Flag bit 0 means that the run has a vertical offset for each of its glyphs. Flag bit 1 means that its glyphs are color glyphs, which a renderer draws in their own colors. A glyph is a color glyph when the font has an image for it in its `sbix` or `CBDT` table, color layers for it in its `COLR` table, or a document for it in its `SVG ` table. Apple Color Emoji keeps its images in `sbix`, and the Noto Color Emoji of Android 9 and 10 keeps them in `CBDT`. Core Text also counts `SVG ` documents as color glyphs (iOS 27.3 SDK, 2026-12-15). A `COLR` layer whose palette index is 0xFFFF asks for the foreground color, and it takes the color of the run's text style. Color belongs to each glyph, not to the font. Apple Color Emoji also holds outline glyphs, such as those of a lone regional indicator and of the digits and # that keycaps use, and Core Text draws them in the text color (iOS 27.2 simulator, 2026-12-15). A writer therefore splits a run where its glyphs change between color and outline, so the first half of a flag that streams in draws in the text color until the second half arrives. The other bits are 0.

A run's glyphs follow the previous run's glyphs, so the runs of a line group cover the glyphs in order. A run with flag bit 0 has its vertical offsets after those of the previous run with flag bit 0, so those runs cover the vertical offsets in order. A run without flag bit 0 holds 0 there, which a reader ignores. A run's text range lies inside its line's range.

### Glyphs

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The glyph id in the run's font |
| 2 | 2 | The start of the glyph's cluster, counted from the start of the run's text range |
| 4 | 4 | The x of the glyph's origin from the run's left edge, a float |

A cluster's start is less than the length of the run's text range. Several glyphs can share a cluster, as the glyphs of a base letter and its marks do.

### Vertical offsets

Each vertical offset is a float of 4 bytes, which moves its glyph down from the baseline.

### Rectangles

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 1 | The kind |
| 1 | 1 | Reserved, 0 |
| 2 | 2 | The index of the color role |
| 4 | 4 | The x of the left edge, a float |
| 8 | 4 | The y of the top edge, a float |
| 12 | 4 | The width, a float of at least 0 |
| 16 | 4 | The height, a float of at least 0 |

The kind is one of these.

- 1 is a background, such as the background of inline code.
- 2 is an underline.
- 3 is a strikethrough.
- 4 is a rule, such as the rule beside a quote or between the rows of a table.

A renderer draws the backgrounds first, then the glyphs, then every other rectangle, each in the order of its array. It cuts an underline around the ink of the glyphs that cross it.

## Reading a line group

A reader checks a line group before it draws it or answers a query from it, in this order, and rejects the line group at the first check that fails.

1. `short` means that the bytes are fewer than 48.
2. `magic` means that the first four bytes are not `RMDL`.
3. `version` means that the major version is not 1.
4. `header-length` means that the header's length is less than 48, is not a multiple of 4, or is more than the bytes.
5. `length` means that the line group's length differs from the number of bytes or from the length that the header's counts give.
6. `limit` means that the line group holds more than 32 lines or more than 4,096 glyphs.
7. `float` means that a float in the header, a line, a run, a glyph, a vertical offset or a rectangle is not finite.
8. `line-runs` means that a line's runs do not follow the previous line's runs, or that the lines do not cover every run.
9. `line-text` means that a line's text range starts before the end of the previous line's range, or that a line's direction is neither 0 nor 1.
10. `run-glyphs` means that a run has no glyph, or that its glyphs do not follow the previous run's glyphs, or that the runs do not cover every glyph.
11. `run-offsets` means that a run's vertical offsets do not follow those of the previous run that has them, or that those runs do not cover every vertical offset.
12. `run-text` means that a run's text range is empty or lies outside its line's range, or that its bidi level is more than 126.
13. `cluster` means that a glyph's cluster starts at or after the end of its run's text range.
14. `bounds` means that the header's top lies below the top of a line's box or ink or of a rectangle, or that its bottom lies above one of their bottoms. It also means that a line's height is negative, that a line's ink top lies below its ink bottom, or that a rectangle's width or height is negative.

A reader accepts a minor version newer than its own. It ignores header bytes past the 48 it knows, flag bits it does not know and reserved bytes, and it skips a rectangle of a kind it does not know when it draws.

## Versions

The major version changes when a reader of the previous version would read a line group wrongly, such as when a field moves or changes its meaning. The minor version changes when a field that readers may ignore appears, such as a new rectangle kind, a new flag bit or a longer header.

## Fixtures

Each directory in `fixtures/display-lists` is one case. It holds its line groups as `1.bin`, `2.bin` and so on, and an `expected.txt` with the transcript that every reader writes for them. A reader takes the line groups in increasing order of the number in their names, so `2.bin` comes before `10.bin`. It passes the case when its transcript equals `expected.txt` byte for byte. `make fixtures` writes every case again from its definition in the layout crate's tests, and `make check-rust` fails when the committed files differ from what it would write.

For each line group, the transcript repeats the file name after `> `. It then writes `rejected` followed by the name of the failed check, or the line group. A line group starts with a line such as `group version=1.0 lines=2 runs=3 glyphs=12 offsets=0 rectangles=1 top=0 bottom=40.5`, which ends with ` continues-from-previous`, ` continues-into-next` or both in that order, as the flag bits say. Each line follows on a line such as `line top=0 height=20 baseline=16 ink=1..19 edges=0..120.5 text=0..12 direction=ltr`. Each of its runs follows, indented by two spaces, on a line such as `run font=0 style=1 level=0 text=0..6 x=0 advance=50.25`, which ends with ` color` for flag bit 1. Each glyph of the run follows, indented by four spaces, on a line such as `glyph 43 cluster=0 x=0`, which ends with a `y=` and the vertical offset for a run with flag bit 0. Each rectangle follows the lines on a line such as `rectangle underline color=2 x=0 y=18 width=50 height=1`, with `unknown-7` as the kind's name for a kind the reader does not know.

A float in the transcript has the fewest significant digits that read back as the same float, and it has no exponent and no trailing `.0`, such as `0`, `-1.5` or `50.25`. The float 100000008 is therefore `100000010`, because 8 significant digits read back as it. If two decimals with that many significant digits read back as the float, the transcript uses the one closer to the float's exact value. If both are equally close, it uses the one further from 0, so the float 16.0703125 is `16.070313` and not `16.070312`. Rust's `Display` writes floats this way (Rust 1.100.1, 2026-12-16). Swift's `description` picks the one with an even last digit on such a tie (iOS 27.2 SDK, 2026-12-16), so the Swift reader's test corrects it.
