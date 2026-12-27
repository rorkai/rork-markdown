# Patch format

The core describes every change to a streamed document as a patch, a byte buffer that a platform decodes and applies to its own model of the document. The iOS library keeps no such model, because it reads the text elements of the core, as [TextEngine.md](TextEngine.md#from-markdown-to-the-screen) describes. This document specifies version 1.0 of that format. The reference consumer in `crates/rork-markdown-oracle` implements it, and the cases in `fixtures/patches` hold golden and malformed patches with the result that every consumer must produce.

Version 1.0 is a draft until the library's first release, and until then it changes without a new version number. From that release on, a change to the meaning of any byte changes the version, as [Versions](#versions) describes.

## The model

A document is a list of blocks in document order. Each block is one top-level block of the Markdown text, so a list or a table stays one block however long it grows. A block has an id, which is a 64-bit number other than 0 that stays the same for as long as the block lives, and a list of records. A block's records form a tree written in preorder. The first record is the block's root. Each record states the size of its subtree, which counts the record itself and all of its descendants, and its depth below the root.

Every record covers a range of the source text. A range counts UTF-16 code units from the start of the text, from its start up to but not including its end, and never splits a surrogate pair. A child's range lies inside its parent's range, and siblings follow one another without overlapping. Blocks follow one another the same way.

A record that holds text is a segment, and it has no children. A text segment shows its source range unchanged. A replaced segment shows a string from the patch instead, such as `&` for the entity `&amp;`. Source that no segment covers shows nothing, as with a `**` delimiter or the `> ` at the start of a quoted line. The rendered text of a block is the text of its segments in order, so a position in that text maps back to the source through the segment that holds it.

No segment covers the marker that a quote takes from the start of a line, such as `> `, even inside a `code` or `html` block. There, a tab that the marker takes only in part follows the rules for code and HTML lines below, because the rest of it belongs to the line. Outside those two kinds of block, no segment covers any of these either.

- Spaces and tabs at the start of a line, including the indentation that a list item strips. This holds inside a code span too, because a paragraph or heading drops them from each of its lines before it parses inlines.
- Spaces and tabs before the line ending of a soft or hard break.
- The backslash of a hard break.

A soft break keeps its line ending in a text segment as the source has it, so a CRLF stays `\r\n` and a lone CR stays `\r`. A hard break is a `replaced` segment that covers only the line ending and shows `\n`, so a reader tells the two apart by the kind of the segment. A line ending inside a code span is neither. A `replaced` segment shows it as a space, unless it becomes the one space that a code span trims from either end of its content, which no segment covers.

Each line of an `html` block and each content line of a `code` block has segments of its own, and no segment spans two lines. The fence lines of a fenced code block are not content, so no segment covers them. The last segment of a line ends after its line ending, or at the end of the source while the line has none. Indentation that the block or its containers strip stays outside every segment. A tab that this stripping takes only in part, so that it loses at least one column and keeps at least one, becomes a `replaced` segment that shows one space for each column it keeps. Tab stops fall every 4 columns, as in CommonMark. A tab that keeps all its columns stays in a text segment as it is.

## Layout

Every integer is unsigned and little-endian. Each field sits at a fixed offset with a fixed width, and nothing is aligned. A reader loads each field with an unaligned load and never casts the bytes to a structure. Offsets count bytes from the start of the patch.

A patch starts with a header. The section table follows it, and the sections follow the table.

### Header

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The magic number, which is the bytes `RMDP` |
| 4 | 2 | The major version, which is 1 |
| 6 | 2 | The minor version, which is 0 |
| 8 | 4 | The length of the header, at least 48 |
| 12 | 4 | The length of the patch |
| 16 | 4 | Flags |
| 20 | 4 | The number of entries in the section table |
| 24 | 8 | The generation, at least 1 |
| 32 | 8 | The base revision |
| 40 | 8 | The new revision |

Bit 0 of the flags marks a full replacement. Bit 1 says that the core replaced malformed UTF-8 in its input with U+FFFD. A writer sets every other bit to 0, and a reader ignores them. A later minor version can add fields after offset 48, and a reader skips them because it reads the section table at the offset that the header length gives.

### Section table

The section table starts where the header ends and holds one 16-byte entry for each section.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The kind of the section |
| 4 | 4 | Reserved |
| 8 | 4 | The offset of the section |
| 12 | 4 | The length of the section in bytes |

| Kind | Section |
| --- | --- |
| 1 | Operations |
| 2 | Records |
| 3 | String pool |
| 4 | Diagnostics |

Every section lies after the section table and inside the patch, and no two sections overlap. An empty section overlaps nothing. A section of a known kind appears at most once, even when it is empty, and a missing one counts as empty. A reader skips the contents of a section of a kind that it does not know, but checks its bounds and overlap like those of any other section.

Every reserved field in this document is 0 when a writer writes it, and a reader ignores it.

### Operations

The operations section holds the operations one after another, and they apply in that order. Each operation starts with a 2-byte opcode, and each opcode has its own fixed layout.

Insert, opcode 1, takes 32 bytes and adds a block.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The opcode, 1 |
| 2 | 2 | Reserved |
| 4 | 4 | The number of records in the new block |
| 8 | 8 | The id of the new block |
| 16 | 8 | The id of the block that the new block follows, or 0 to insert it first |
| 24 | 4 | The index of the block's root in the records section |
| 28 | 4 | Reserved |

Replace, opcode 2, takes 32 bytes plus 12 bytes for each ancestor. It removes a run of records from a block and inserts new records in their place.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The opcode, 2 |
| 2 | 2 | The number of ancestors, from 1 to 64 |
| 4 | 4 | The index in the block of the first record to remove, at least 1 |
| 8 | 8 | The id of the block |
| 16 | 4 | The number of records to remove |
| 20 | 4 | The number of records to insert |
| 24 | 4 | The index of the first inserted record in the records section |
| 28 | 4 | Reserved |

Each ancestor entry follows in 12 bytes.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The index of the ancestor in the block |
| 4 | 4 | The size of its subtree after the change |
| 8 | 4 | The end of its range after the change |

The entries run from the block's root down to the parent of the run, so the first has index 0 and each one after it is a child of the one before. The removed records form whole subtrees whose roots are children of that parent, and so do the inserted records. If no records are removed, the inserted records go before the record at the given index. If that index is one past the end of the parent's subtree, they go after the parent's last child. The ancestor entries let a reader check the tree around the run without walking the whole block.

A writer keeps its patches small. An Update carries a new kind, new flags or new values. The ancestor entries of a Replace carry the new subtree sizes and range ends of records that are not segments. Every other change goes into the run of a Replace, and a run sends again a record that does not change only when the record lies inside or between records whose subtrees change. These changes need a run.

- A record appears or disappears.
- The start of a record moves.
- The end of a segment moves.
- A record ends up under another parent, even when its range stays the same.

A run never holds a block's root, so when the root's start moves, the writer removes the block and inserts it again. A writer places no record more than 63 levels below a block's root, so that the 64 ancestor entries a Replace can hold reach every record. From the first line whose Markdown nests deeper, it shows the rest of the document as plain text with a Plain text from here, which keeps the work for deep nesting in proportion to the input. A range end that moves where no run holds it and no ancestor entry names it goes into a Replace with an empty run, whose index is one past the end of the moving record's subtree.

A block can get several Replaces in one patch, but at most eight, because a reader moves the records after each run and more runs would make its work grow faster than the block. They go out in document order, so each index counts the records as the Replaces before it left them. A reader checks the ranges after each operation, as the `range` failure below describes. When two Replaces would leave the ranges out of order between them, the writer sends one run under a record that holds both changes instead. When text arrives at the end of a block, each run starts as deep and as late as these rules allow.

The records before a block's first run change only through an Update or through the sizes and range ends that ancestor entries give. Text before that run can still move, because a reader lays out whole lines, and because such an Update can change how an earlier record looks, such as a list that turns loose.

Update, opcode 3, takes 40 bytes. It changes the kind, flags and values of one record, and it changes neither the tree nor any range.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The opcode, 3 |
| 2 | 2 | The new kind |
| 4 | 4 | The index of the record in the block |
| 8 | 8 | The id of the block |
| 16 | 2 | The new flags |
| 18 | 2 | Reserved |
| 20 | 16 | The four new values |
| 36 | 4 | Reserved |

Remove, opcode 4, takes 16 bytes and deletes a block.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The opcode, 4 |
| 2 | 6 | Reserved |
| 8 | 8 | The id of the block |

Plain text from here, opcode 5, takes 8 bytes. From its offset on, the platform shows the text it holds as plain text. It is the last operation of its patch, and its offset is no earlier than the end of the last block and no later than the end of the source. Once the model has one, no ordinary patch holds another. A full replacement starts from an empty model, so it can hold a new one.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The opcode, 5 |
| 2 | 2 | Reserved |
| 4 | 4 | The UTF-16 offset where plain text begins |

A full replacement starts from an empty document. It holds only Insert operations, followed by at most one Plain text from here. A reader builds the new document aside and swaps it in whole.

An opcode that a reader does not know rejects the patch, because skipping an operation would leave the model wrong.

### Records

The records section is an array of 36-byte records. An Insert names the records of its block, and a Replace names the records it inserts. A record that no operation names is never read.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 2 | The kind |
| 2 | 2 | Flags whose meaning depends on the kind |
| 4 | 2 | The depth below the block's root, which is 0 for the root |
| 6 | 2 | Reserved |
| 8 | 4 | The size of the subtree, at least 1 |
| 12 | 4 | The start of the range |
| 16 | 4 | The end of the range |
| 20 | 16 | Four values whose meaning depends on the kind |

| Kind | Name | Flags | Values |
| --- | --- | --- | --- |
| 1 | `paragraph` | | |
| 2 | `heading` | Bit 0 marks a setext heading | Value 0 is the level, from 1 to 6 |
| 3 | `quote` | | |
| 4 | `list` | Bit 0 marks an ordered list and bit 1 a loose list | Value 0 is the start number of an ordered list, and value 1 is the ASCII code of its delimiter |
| 5 | `item` | Bit 0 marks a task and bit 1 a checked task | Value 0 is the UTF-16 offset in the source where the marker of a task starts, such as `[ ]` |
| 6 | `code` | Bit 0 marks a fenced block | Values 0 and 1 reference the info string |
| 7 | `math` | Bit 0 marks a formula that is still open | Value 0 is the opening delimiter, which is 2 for `$$`, 4 for `\[` and 5 for a math fence |
| 8 | `table` | | Value 0 is the number of columns |
| 9 | `row` | Bit 0 marks the header row | |
| 10 | `cell` | | Value 0 is the alignment, which is 0 for none, 1 for left, 2 for center and 3 for right |
| 11 | `thematic-break` | | |
| 12 | `html` | | |
| 32 | `text` | | Value 2 is the width of the text that the segment shows, in half ems, and value 3 is the number of line endings in it, with a CRLF as one |
| 33 | `replaced` | | Values 0 and 1 reference the text that the segment shows, and value 2 is its width in half ems |
| 34 | `emphasis` | | |
| 35 | `strong` | | |
| 36 | `strikethrough` | | |
| 37 | `code-span` | | |
| 38 | `link` | Bit 0 marks an autolink | Values 0 and 1 reference the destination, and values 2 and 3 reference the title |
| 39 | `image` | | Values 0 and 1 reference the destination, and values 2 and 3 reference the title |
| 40 | `inline-math` | Bit 0 marks a formula that is still open, and bit 1 a single `$` that still waits | Value 0 is the opening delimiter, which is 1 for `$` and 3 for `\(` |
| 41 | `inline-html` | | |

The `text` and `replaced` kinds are segments, so their subtree size is 1. A segment's width counts two half ems for each character that is Wide or Fullwidth in `EastAsianWidth.txt` of Unicode 18.0.0 and one for every other character, so a reader can estimate the height of a block before it lays the block out. `rmd_text_counts` counts the width of text before it is parsed the same way. A `thematic-break` has no children. An `html` block holds its lines as segments, like `code`, and an `inline-html` record holds the segments of the tag it covers. The destination and title that a `link` or an `image` references come with their backslash escapes and character references resolved. A URI autolink has no backslash escapes, so only its character references resolve, and the destination of an email autolink is `mailto:` followed by the address. A reference is an offset and a length in bytes into the string pool, and the bytes it covers are valid UTF-8. A value that the table does not name is reserved. The bounds in the table bind the writer, and a reader does not reject a patch for a value outside them. A reader keeps a record of a kind that it does not know in its model, together with the record's subtree, because a later Update can give it a known kind. When it renders, it skips that subtree and shows the record's source range as plain text.

An `emphasis`, `strong`, `strikethrough` or `code-span` record can arrive before its closing delimiter does. Until then no segment covers its opening delimiter, and its range can end before the text so far does. If the content that holds it ends first, a later patch takes the record away, and a `text` segment covers the delimiter.

A `link` or an `image` record can arrive once the `(` after its `]` does. Its destination and title are empty until the `)` arrives, and it ends before the address. If the text after the `(` turns out to be no address, a later patch takes the record away, and its source shows as text, unless the text in the brackets names a link definition.

A `math` record is a display formula, which can stand wherever a `code` record can, as the root of its block or as a child of a `quote` or an `item`. Its lines have segments as the content lines of a `code` block do, except that its first line starts after the opening delimiter and its last line ends before the closing one. No segment covers either delimiter or the fence lines of a math fence. An `inline-math` record holds a `replaced` segment that covers its opening delimiter and shows U+2066 LEFT-TO-RIGHT ISOLATE, the segments of its content and, once it closes, a `replaced` segment that covers its closing delimiter and shows U+2069 POP DIRECTIONAL ISOLATE. A line ending inside it stays in a `text` segment, and in a table cell each `\|` in it is a `replaced` segment that shows `|`. While a single `$` waits, its record instead holds `text` segments over its whole source, the `$` included. The source that the core holds back at the end of an open formula, such as a control word that may still grow, has no segment until the core lets it show. [Math.md](Math.md) describes when each flag changes.

### String pool and diagnostics

The string pool holds the UTF-8 text that records reference. Nothing else reads it.

The diagnostics section is an array of 16-byte entries that tell the platform what the core did with its input. The platform may log them, and a reader ignores an entry whose code it does not know.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | The code |
| 4 | 4 | A value whose meaning depends on the code |
| 8 | 4 | The start of the range the entry is about, in UTF-16 code units of the source |
| 12 | 4 | The end of that range |

Code 1 means that the core replaced malformed UTF-8 in the range with U+FFFD.

## Applying a patch

The platform holds the source text of the document, the live generation, the last revision it applied and the blocks. It starts at generation 1 and revision 0 with no blocks. A reset gives it new source text and a newer generation, and it empties the model and sets the revision back to 0. Patches reach the platform in the order the core wrote them, so a snapshot covers every patch that arrived before it.

A patch applies whole or not at all. The platform checks it in four stages and reports the first check that fails, in the order below, so that every reader reports the same failure for the same patch. First it checks the header.

1. `truncated` means that the buffer is shorter than 48 bytes.
2. `magic` means that the magic number is wrong.
3. `major-version` means that the major version is not 1.
4. `header-length` means that the header length is under 48 or past the end of the buffer.
5. `patch-length` means that the patch length differs from the length of the buffer.

Then it compares the patch's generation and revisions with its own, in this order.

- A patch from an older generation is dropped without a word, because a reset already replaced it.
- A patch from a newer generation fails the `generation` check.
- A full replacement whose new revision is older than the last applied revision is dropped without a word.
- An ordinary patch that arrives while the platform waits for a snapshot is ignored.
- After a failed full replacement, the next ordinary patch is ignored too, and the platform asks for a snapshot then.
- If an ordinary patch's base revision is not the last applied revision, there is a gap. The platform asks the core for a snapshot and ignores ordinary patches until a full replacement arrives.
- An ordinary patch whose new revision is not after its base revision fails the `revision` check.

6. `generation` means that the patch's generation is newer than the live generation.
7. `revision` means that an ordinary patch's new revision is not after its base revision.

Next the platform decodes the sections.

8. `section-table` means that the section table does not fit between the header and the end of the patch.
9. `section-bounds` means that a section starts before the end of the section table or ends past the end of the patch.
10. `section-overlap` means that two sections overlap.
11. `duplicate-section` means that a known kind of section appears twice.
12. `records` means that the length of the records section is not a multiple of 36.
13. `diagnostics` means that the length of the diagnostics section is not a multiple of 16.

Then it decodes each operation in order and stops at the first that fails one of these checks. Within an operation, it reads the records in order and runs every check on a record before it reads the next, so the first record that fails decides the failure. Within a record, it checks every string reference against the pool before it decodes any of them. An Update counts as one record of its new kind, and its values are checked when the Update is read.

14. `opcode` means that the opcode is unknown, or that a full replacement holds an operation other than Insert and Plain text from here.
15. `plain-text-position` means that an operation follows a Plain text from here.
16. `ancestor-count` means that a Replace has no ancestors or more than 64.
17. `operation-bounds` means that the operation does not fit in the operations section. A reader that reaches the end of the section before it can read an opcode or a Replace's ancestor count reports this check too.
18. `record-reference` means that the records an operation names reach past the records section, or that an Insert names no records. A Replace that inserts no records names none, so the index of its first inserted record is not checked.
19. `subtree` means that a record's subtree size is 0, that its subtree reaches past the records the operation names, or that a segment has children. The root of an Insert's block covers all of its records, and the records a Replace inserts form whole subtrees.
20. `depth` means that an Insert's root has a depth other than 0, that a record a Replace inserts outside the subtree of an earlier inserted record has a depth other than the first inserted record's, or that a child's depth is not one more than its parent's.
21. `range` means that a range ends before it starts, that a child's range is not inside its parent's range, or that siblings overlap or are out of order.
22. `string-reference` means that a reference reaches past the string pool.
23. `utf8` means that a reference covers bytes that are not valid UTF-8.

Finally it applies each operation in order to a copy of its model and stops at the first that fails one of these checks.

24. `missing-block` means that an operation names a block that does not exist, or that an Insert follows one.
25. `duplicate-block` means that an Insert uses the id 0 or the id of a block that exists.
26. `record-index` means that a Replace or an Update names an index outside its block, or that a Replace starts at index 0.
27. `ancestor` means that the ancestor entries do not run from the root to a parent of the removed records, that the removed records are not whole subtrees under that parent, that the inserted records do not sit one level below it, or that an ancestor's new subtree size differs from its old size minus the removed records plus the inserted ones.
28. `segment` means that an Update gives a segment's kind to a record that has children, or that a Replace names a segment as the parent of its run.
29. `range` means that the inserted records do not fit between their siblings inside their parent's new range, that an ancestor's new range end is before its start, before the end of its last child, after the end of its own parent or after the start of its next sibling, or that a block overlaps the blocks around it.
30. `source-range` means that a range ends past the end of the source the platform holds or splits a surrogate pair.
31. `plain-text-offset` means that a Plain text from here starts before the end of the last block, past the end of the source or inside a surrogate pair, that the model already has one, or that a block ends after it.

If every check passes, the patch's new revision becomes the last applied revision. A full replacement also ends the wait for a snapshot and the plain text that a failed one left.

When a check fails, the platform keeps its model. If the patch is a full replacement that passed the header checks, the platform shows the document as plain text and does not ask for another snapshot until the next ordinary patch arrives. Any other failed patch counts as ordinary, because a reader cannot trust the flags of a header that failed. The platform then asks for a snapshot, even when it already waits for one, because the failed patch may have been that snapshot.

The core serves at most one snapshot per revision, so a request can come back without a snapshot. If the platform still waits for one, it then shows the document as plain text, and the next ordinary patch asks again, because the core has new input by then. If an earlier request already brought a snapshot, the empty answer changes nothing.

## Versions

A reader rejects a patch whose major version it does not know. A minor version adds only what an older reader can skip, which is header fields after offset 48, kinds of section, kinds of record, flag bits and diagnostic codes. Every other change, such as a new opcode or a new meaning for an existing field, needs a new major version.

## Fixtures

Each directory in `fixtures/patches` is one case. Its `input.txt` lists steps, one per line, and the patches it names sit next to it as `.bin` files. Its `expected.txt` holds the transcript that every consumer writes when it runs the steps, and a consumer passes the case when its transcript equals that file byte for byte. `make fixtures` writes every case again from its definition in the reference consumer, and `make check-rust` fails when the committed files differ from what it would write. The cases are written by hand and test each check at least once. They do not cover long random sequences of patches, which a fuzzer will test along with Miri runs in a nightly job. That work is planned for milestone 1, which follows the check of the design on real devices.

A step is one of these lines.

- `append "text"` adds text to the source that the consumer holds.
- `reset 2 "text"` replaces the source and makes 2 the live generation.
- `patch 3.bin` delivers the patch in that file.
- `no-snapshot` means that the core answered a snapshot request without a snapshot.

A quoted string escapes a quotation mark as `\"`, a backslash as `\\`, a line feed as `\n`, a carriage return as `\r` and a tab as `\t`. Any other character in the Unicode general category Cc is written as `\u{1B}`, with the code point in uppercase hexadecimal, and every other character stands for itself. The transcript quotes text the same way.

The transcript repeats each step after `> `. After a `reset`, it writes the model. After a `no-snapshot`, it writes `plain text` if the consumer was waiting for a snapshot, and then the model. After a `patch`, it writes the outcome and then the model. The outcome of a patch is one of these lines.

- `applied`
- `dropped older-generation` or `dropped older-revision`
- `ignored awaiting-snapshot`
- `gap`
- `rejected` followed by the name of the failed check

A line `request snapshot` follows when the consumer asks for a snapshot, and a line `plain text` follows when a full replacement failed and the consumer shows the document as plain text. After an applied patch, the transcript writes a `replaced-input` line when the patch has flag bit 1, and a line such as `diagnostic replaced-input 4..5 value=0` for each diagnostic whose code it knows.

The model starts with a line such as `model generation=1 revision=3`. That line ends with `plain-text-from=12` when the generation has a Plain text from here, with `awaiting-snapshot` while the consumer waits for a snapshot, and with `plain-text` while it shows the document as plain text. Each block follows as a line such as `block 7`, and each of its records follows on its own line, indented by two spaces for the block and two more for each level of depth. A record's line holds its name, its range such as `0..12`, then `flags=1` if its flags are not 0 and `values=2,0,0,0` if any of its values is not 0, reserved ones included. A `text` segment's line ends with its source text in quotation marks, and a `replaced` segment's line ends with its string in quotation marks. Neither shows its values. A `code` record shows `info="…"` instead of its values, and a `link` or an `image` shows `destination="…" title="…"`. A record of an unknown kind shows as `unknown kind=200 3..9` with its source text in quotation marks and without its flags or values, and its subtree does not appear.
