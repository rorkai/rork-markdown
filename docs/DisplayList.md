# Display list format

The core's text layout describes each laid-out paragraph as a display list, which a platform renderer draws and which the core's geometry queries read. This document specifies version 1.0 of that format. The reader and the writer in `crates/rork-markdown-layout` implement it, and so does the reader `LineGroup` in the Swift package. The cases in `fixtures/display-lists` let a reader in another language check itself against them.

Version 1.0 is a draft until the library's first release, and until then it changes without a new version number. From that release on, a change to the meaning of any byte changes the version, as [Versions](#versions) describes.

## The model

A paragraph is any unit of text that the core lays out on its own, such as a heading, a list item's paragraph or a stretch of lines of a long code block. Its display list is a sequence of line groups. A line group is one byte buffer that holds up to 32 consecutive lines of the paragraph, with their glyph runs, glyphs, decorations and inline boxes. A line group never changes once the core builds it, so a renderer can keep what it built for a line group for as long as it holds that line group. When the core lays out a paragraph again, it builds all of the paragraph's line groups again.

A line group holds at most 4,096 glyphs. A line with more glyphs, such as a long line of code, continues into the next line group. The line then has an entry in each line group it reaches. Each entry has the line's top, height and baseline, and the text range, ink and edges of the part of the line that its runs and inline boxes hold. The header's flags say which ends continue.

Positions are 32-bit floats in the unit that the host lays out in, which is a point on iOS and a pixel on Android. The origin is the paragraph's top left corner, x grows to the right and y grows down. A text range counts UTF-16 code units of the paragraph's rendered text from the start of the paragraph, from its start up to but not including its end.

A line's runs are in visual order, from left to right, and so are the glyphs of each run, whatever the run's direction, except inside an inline box. A renderer draws the arrays in the order they lie and never reorders anything. A run's text range is in logical order, so the clusters of the glyphs in a right-to-left run count down.

Formulas and attachments lie on their lines as inline boxes. The inline boxes of an inline formula are its parts between the places where a line may break, as [Math.md](Math.md#formulas-in-a-paragraph) describes. A display formula is one inline box, which has a line of its own unless it follows other text, such as the marker of a list item. An attachment is one inline box, of a size that the host gives, which takes the place of one U+FFFC in the paragraph's text. The host shows a picture or another view of its own there, as with an `NSTextAttachment`, so the inline box holds nothing to draw. Each line lists its inline boxes in visual order, and each inline box lists the runs, rectangles and strokes that draw it, so a renderer can move them together when the inline box scrolls sideways. An inline box's runs lie together among the line's runs, in the inline box's place in the visual order. Inside an inline box, runs and their glyphs may come in any order, because a formula's glyphs overlap, as a numerator overlaps its denominator. An inline box, not its glyphs, gives the formula's caret positions and hit area.

A glyph's origin is the run's x plus the glyph's x, on the line's baseline. A run whose flags say so also has a vertical offset for each glyph, which moves the glyph down from the baseline, or up when it is negative.

A run names its font instance and its text style by index. Font instance 3 is the fourth font instance that the core's shared font state registered, and the platform keeps the font handle for each index. Text style 2 is the third text style of the theme that the platform gave the core, which names the color role of the run's glyphs. A rectangle and a stroke name their color role by index into the theme's color roles. The platform resolves each color role to a color when it draws, so a change of appearance needs no new display list.

## Layout

Every integer is unsigned and little-endian, and every float is an IEEE 754 32-bit float, little-endian. Every field sits at a fixed offset with a fixed width. Each array starts at an offset that is a multiple of 4, and each entry's length is a multiple of 4, so a reader on a little-endian machine may bind the bytes of an array to a matching structure where the buffer starts on a 4-byte boundary. Offsets in the tables count bytes from the start of the entry.

A line group starts with a header. Seven arrays follow it in this order, with no gap between them.

1. Lines, 64 bytes each.
2. Runs, 32 bytes each.
3. Glyphs, 8 bytes each.
4. Vertical offsets, 4 bytes each.
5. Rectangles, 20 bytes each.
6. Strokes, 24 bytes each.
7. Inline boxes, 64 bytes each.

### Header

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The magic number, which is the bytes `RMDL` |
| 4 | 2 | The major version, which is 1 |
| 6 | 2 | The minor version, which is 0 |
| 8 | 4 | The length of the header, at least 56 and a multiple of 4 |
| 12 | 4 | The length of the line group |
| 16 | 4 | The number of lines, at most 32 |
| 20 | 4 | The number of runs |
| 24 | 4 | The number of glyphs, at most 4,096 |
| 28 | 4 | The number of vertical offsets |
| 32 | 4 | The number of rectangles |
| 36 | 4 | The number of strokes |
| 40 | 4 | The number of inline boxes |
| 44 | 4 | Flags |
| 48 | 4 | The top of the line group, a float |
| 52 | 4 | The bottom of the line group, a float |

The length of the line group is the length of the header plus, for each array, its count from the header times the length of its entries.

Flag bit 0 means that the first line continues the last line of the previous line group. Flag bit 1 means that the last line continues into the next line group. The other bits are 0.

The top lies at or above the top of every line's box and ink, every rectangle and every stroke, and the bottom lies at or below their bottoms, so a renderer can skip a line group that lies outside the area it draws. A stroke's top and bottom lie half its thickness beyond its higher and lower end points. A writer gives the smallest top and the largest bottom, and 0 for both in a line group without lines, rectangles or strokes.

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
| 44 | 4 | The index of the line's first inline box |
| 48 | 4 | The number of the line's inline boxes |
| 52 | 1 | The paragraph's direction, 0 for left to right and 1 for right to left |
| 53 | 3 | Reserved, 0 |
| 56 | 4 | The top of the ink that the lines around stay clear of |
| 60 | 4 | The bottom of the ink that the lines around stay clear of |

The first seven fields and the last two are floats. The ink is what the line's glyphs and its inline boxes cover, which can reach above or below the line box in scripts such as Burmese. The content's edges leave out the whitespace at the line's logical end, so a host can fit a bubble to the widest line. They hold every inline box that does not scroll sideways, so a line that holds only `\boxed{\quad}` keeps the box's width. A line without glyphs or inline boxes has no runs, its ink top and bottom equal its top, and its edges both lie where its text would start.

The lines around stay clear of all ink but one kind. Fonts draw some characters past the line box to join the lines around them, such as U+2502, the vertical line that boxes in a terminal are made of. What those draw past the box does not count. In a line without ink that counts, both edges equal the ink's top. A renderer that places paragraphs under each other moves two lines apart only where this ink of one would reach into that of the other, as the core does with the lines of a paragraph.

A line's runs follow the previous line's runs, so the lines of a line group cover the runs in order, and its inline boxes follow the previous line's inline boxes in the same way. A line's text range starts at or after the end of the previous line's range, and it holds the range of each of its inline boxes.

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

An even bidi level means left to right and an odd one right to left, as UAX #9 defines them. Explicit embeddings reach at most level 125, and rule I2 can raise a resolved level to 126. Flag bit 0 means that the run has a vertical offset for each of its glyphs. Flag bit 1 means that its glyphs are color glyphs, which a renderer draws in their own colors. A glyph is a color glyph when the font has an image for it in its `sbix` or `CBDT` table, color layers for it in its `COLR` table, or a document for it in its `SVG ` table. Apple Color Emoji keeps its images in `sbix`, and the Noto Color Emoji of Android 9 and 10 keeps them in `CBDT`. Core Text also counts `SVG ` documents as color glyphs (iOS 27.3 SDK, 2026-12-15). A `COLR` layer whose palette index is 0xFFFF asks for the foreground color, and it takes the color of the run's text style. An `SVG ` document that paints with `currentColor` and sets no `color` of its own takes that color too. Color belongs to each glyph, not to the font. Apple Color Emoji also holds outline glyphs, such as those of a lone regional indicator and of the digits and # that keycaps use, and Core Text draws them in the text color (iOS 27.2 simulator, 2026-12-15). A writer therefore splits a run where its glyphs change between color and outline, so the first half of a flag that streams in draws in the text color until the second half arrives. Flag bit 2 means that the run's text hangs past the end of its line, as the spaces at the end of a line that wraps do, so the content's edges leave the run out. The core's geometry reads it to tell that text from the line's content, and a renderer draws the run as it draws any other. The other bits are 0.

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
- 4 is a rule, such as the rule beside a quote, between the rows of a table or in a fraction.
- 5 is the box of an unchecked task list item.
- 6 is the box of a checked task list item.

A renderer draws the backgrounds first, then the glyphs, then every other rectangle and then the strokes, each in the order of its array. It cuts an underline around the ink of the glyphs that cross it. It draws a task box inside its rectangle in the platform's own style for a task list item, with the colors of that style, so it ignores the color role of a task box, which a writer sets to 0.

### Strokes

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The index of the color role |
| 2 | 2 | Reserved, 0 |
| 4 | 4 | The x of the start, a float |
| 8 | 4 | The y of the start, a float |
| 12 | 4 | The x of the end, a float |
| 16 | 4 | The y of the end, a float |
| 20 | 4 | The thickness, a float of at least 0 |

A stroke is a straight line from its start to its end, such as the diagonal line that cancels a term in a formula, which a rectangle cannot draw. It is centered on the line between its end points and ends square at each of them, with no cap that reaches past them.

### Inline boxes

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The identity of the formula or attachment |
| 4 | 4 | The start of the text range of the whole formula or attachment |
| 8 | 4 | The length of the text range of the whole formula or attachment |
| 12 | 4 | The start of the inline box's text range |
| 16 | 4 | The length of the inline box's text range, at least 1 |
| 20 | 4 | The left edge of the inline box, a float |
| 24 | 4 | The right edge of the inline box, a float |
| 28 | 4 | The height of the inline box above the baseline, a float |
| 32 | 4 | The depth of the inline box below the baseline, a float |
| 36 | 4 | The index of the inline box's first run |
| 40 | 4 | The number of the inline box's runs |
| 44 | 4 | The index of the inline box's first rectangle |
| 48 | 4 | The number of the inline box's rectangles |
| 52 | 4 | The index of the inline box's first stroke |
| 56 | 4 | The number of the inline box's strokes |
| 60 | 1 | Flags |
| 61 | 1 | The bidi level, at most 126 |
| 62 | 2 | Reserved, 0 |

A formula's identity is the offset of its opening delimiter in the document's source, in UTF-16 code units, as [Formula identity](Math.md#formula-identity) describes. It stays the same while the formula streams in, so a platform keeps what it holds for a formula under it. The inline boxes of a formula cover its text range. An inline formula's first inline box starts at its U+2066 and its last inline box ends after its U+2069, or at the end of its text while it has not closed. A display formula's one inline box covers the lines of its content, and its U+2066 and U+2069 when it follows other text. It also holds the formula's tag, whose glyphs are among its runs, so its box reaches the tag at the right edge of the line's box and grows down to a tag that moves below the formula. A formula without content has no inline boxes.

Flag bit 1 means that the inline box is an attachment. Its identity is the number that the host gave the attachment. Both of its text ranges are the one code unit of its U+FFFC, and it has no runs, rectangles or strokes.

The box lies on the line's baseline. The edges of a formula's box hold the formula's spacing as well as its ink, so an invisible space at a formula's edge still counts. An inline box that follows another inline box of its formula on the same line starts where that inline box ends, so its box holds the space between them and the formula leaves no gap on the line. Its left edge lies at or left of its right edge. Its depth can be negative but not below the negative of its height, so the box never ends above where it starts. The box lies inside its line's ink and, unless the inline box scrolls sideways, inside the line's content edges.

An inline box's runs lie inside its line's runs, and its rectangles and strokes inside their arrays. Its runs start at or after the end of the previous inline box's runs in the line group, and the same holds for its rectangles and for its strokes. An inline box with rules but no glyphs, such as `\boxed{\quad}`, has no runs. An inline box's text range lies inside the range of its whole formula or attachment and its line's range, and so does the text range of each of its runs. Geometry queries take the positions of formulas and attachments from their inline boxes, not from the clusters of runs. The bidi level tells them where an inline box's text starts. It is even for a formula, whose content runs from left to right, so the text starts at the left edge. An attachment has the level that UAX #9 gives its U+FFFC, and an odd level puts the start of its text at the right edge.

An inline box of a formula that is wider than its line scrolls sideways in a view of its own, as request 8 in [Math.md](Math.md#requests-to-the-text-engine) describes. Flag bit 0 means that the inline box scrolls this way, so a renderer draws its runs, rectangles and strokes in that view, moved by the view's offset and clipped to it. An attachment never scrolls, so one wider than its line reaches past the end of the line. The flag bits after bit 1 are 0.

An inline box longer than 4,096 glyphs continues into the next line group with its line. Its entry then repeats in each line group that it reaches, with the same identity, ranges, box and flags, and lists the runs, rectangles and strokes that lie in that line group.

## Reading a line group

The core checks each line group when it writes it, so a renderer that takes the line group straight from the core reads it without checking it again. A reader of bytes from anywhere else, such as a file, first checks a line group in this order, and rejects it at the first check that fails.

1. `short` means that the bytes are fewer than 56.
2. `magic` means that the first four bytes are not `RMDL`.
3. `version` means that the major version is not 1.
4. `header-length` means that the header's length is less than 56, is not a multiple of 4, or is more than the bytes.
5. `length` means that the line group's length differs from the number of bytes or from the length that the header's counts give.
6. `limit` means that the line group holds more than 32 lines or more than 4,096 glyphs.
7. `float` means that a float in the header, a line, a run, a glyph, a vertical offset, a rectangle, a stroke or an inline box is not finite.
8. `line-runs` means that a line's runs do not follow the previous line's runs, or that the lines do not cover every run.
9. `line-pieces` means that a line's inline boxes do not follow the previous line's inline boxes, or that the lines do not cover every inline box.
10. `line-text` means that a line's text range starts before the end of the previous line's range, or that a line's direction is neither 0 nor 1.
11. `run-glyphs` means that a run has no glyph, or that its glyphs do not follow the previous run's glyphs, or that the runs do not cover every glyph.
12. `run-offsets` means that a run's vertical offsets do not follow those of the previous run that has them, or that those runs do not cover every vertical offset.
13. `run-text` means that a run's text range is empty or lies outside its line's range, or that its bidi level is more than 126.
14. `cluster` means that a glyph's cluster starts at or after the end of its run's text range.
15. `piece-runs` means that an inline box's runs lie outside its line's runs or start before the end of the previous inline box's runs.
16. `piece-decorations` means that an inline box's rectangles or strokes lie outside their arrays, or start before the end of the previous inline box's rectangles or strokes.
17. `piece-text` means that an inline box's text range is empty or lies outside the range of its whole formula or attachment or its line's range, that one of its runs has a text range outside the inline box's range, or that its bidi level is more than 126.
18. `bounds` means that the header's top lies below the top of a line's box or ink, a rectangle or a stroke, or that its bottom lies above one of their bottoms. It also means that a line's height is negative, that a line's ink top lies below its ink bottom, that the ink that the lines around stay clear of reaches outside the line's ink or has its top below its bottom, or that a rectangle's width or height or a stroke's thickness is negative. It also means that an inline box's right edge lies left of its left edge, that its depth is less than the negative of its height, or that its box reaches outside the ink that the lines around its line stay clear of, or outside the line's content edges when the inline box does not scroll.

A reader accepts a minor version newer than its own. It ignores header bytes past the 56 it knows, flag bits it does not know and reserved bytes, and it skips a rectangle of a kind it does not know when it draws.

## Versions

The major version changes when a reader of the previous version would read a line group wrongly, such as when a field moves or changes its meaning. The minor version changes when a field that readers may ignore appears, such as a new rectangle kind, a new flag bit or a longer header.

## Fixtures

Each directory in `fixtures/display-lists` is one case. It holds its line groups as `1.bin`, `2.bin` and so on, and an `expected.txt` with the transcript that every reader writes for them. A reader takes the line groups in increasing order of the number in their names, so `2.bin` comes before `10.bin`. It passes the case when its transcript equals `expected.txt` byte for byte. `make fixtures` writes every case again from its definition in the layout crate's tests, and `make check-rust` fails when the committed files differ from what it would write.

For each line group, the transcript repeats the file name after `> `. It then writes `rejected` followed by the name of the failed check, or the line group. A line group starts with a line such as `group version=1.0 lines=2 runs=3 glyphs=12 offsets=0 rectangles=1 strokes=0 pieces=0 top=0 bottom=40.5`, which ends with ` continues-from-previous`, ` continues-into-next` or both in that order, as the flag bits say. Each line follows on a line such as `line top=0 height=20 baseline=16 ink=1..19 edges=0..120.5 text=0..12 direction=ltr`, which ends with a `clear-ink=` such as ` clear-ink=4..16` when the ink that the lines around stay clear of differs from the line's ink. Each of its runs follows, indented by two spaces, on a line such as `run font=0 style=1 level=0 text=0..6 x=0 advance=50.25`, which ends with ` color` for flag bit 1 and then ` hangs` for flag bit 2. Each glyph of the run follows, indented by four spaces, on a line such as `glyph 43 cluster=0 x=0`, which ends with a `y=` and the vertical offset for a run with flag bit 0. Each of the line's inline boxes follows its runs, indented by two spaces, on a line such as `piece object=40 object-text=3..20 text=3..12 level=0 edges=24..61.5 height=12 depth=4 runs=1..3 rectangles=0..1 strokes=0..0`, which ends with ` scrolls` for flag bit 0 and then ` attachment` for flag bit 1. The object is the whole formula or attachment. Its runs, rectangles and strokes are ranges of indices into the line group's arrays. Each rectangle follows the lines on a line such as `rectangle underline color=2 x=0 y=18 width=50 height=1`, with `unknown-7` as the kind's name for a kind the reader does not know. Each stroke follows the rectangles on a line such as `stroke color=2 start=0,18 end=10,4 thickness=1`.

A float in the transcript has the fewest significant digits that read back as the same float, and it has no exponent and no trailing `.0`, such as `0`, `-1.5` or `50.25`. The float 100000008 is therefore `100000010`, because 8 significant digits read back as it. If two decimals with that many significant digits read back as the float, the transcript uses the one closer to the float's exact value. If both are equally close, it uses the one further from 0, so the float 16.0703125 is `16.070313` and not `16.070312`. Rust's `Display` writes floats this way (Rust 1.100.1, 2026-12-16). Swift's `description` picks the one with an even last digit on such a tie (iOS 27.2 SDK, 2026-12-16), so the Swift reader's test corrects it.
