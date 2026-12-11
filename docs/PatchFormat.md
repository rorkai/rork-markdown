# Patch format

The core describes every change to a streamed reply as a patch, a byte buffer that the platform decodes and applies to its own model of the reply. This document specifies version 1.0 of that format. The reference consumer in `crates/rork-markdown-oracle` implements it, and the cases in `fixtures/patches` hold golden and malformed patches with the result that every consumer must produce.

Version 1.0 is a draft until the library's first release, and until then it changes without a new version number. From that release on, a change to the meaning of any byte changes the version, as [Versions](#versions) describes.

## The model

A reply is a list of blocks in document order. Each block is one top-level block of the Markdown text, so a list or a table stays one block however long it grows. A block has an id, which is a 64-bit number other than 0 that stays the same for as long as the block lives, and a list of records. A block's records form a tree written in preorder. The first record is the block's root. Each record states the size of its subtree, which counts the record itself and all of its descendants, and its depth below the root.

Every record covers a range of the reply's source text. A range counts UTF-16 code units from the start of the reply, from its start up to but not including its end, and never splits a surrogate pair. A child's range lies inside its parent's range, and siblings follow one another without overlapping. Blocks follow one another the same way.

A record that holds text is a segment, and it has no children. A text segment shows its source range unchanged. A replaced segment shows a string from the patch instead, such as `&` for the entity `&amp;`. Source that no segment covers shows nothing, as with a `**` delimiter or the `> ` at the start of a quoted line. The rendered text of a block is the text of its segments in order, so a position in that text maps back to the source through the segment that holds it.

No segment covers the marker that a quote takes from the start of a line, such as `> `, even inside a `code` or `html` block. Outside those two kinds of block, no segment covers any of these either.

- Spaces and tabs at the start of a line, including the indentation that a list item strips. This holds inside a code span too, because a paragraph or heading drops them from each of its lines before it parses inlines.
- Spaces and tabs before the line ending of a soft or hard break.
- The backslash of a hard break.

A soft break keeps its line ending in a text segment as the source has it, so a CRLF stays `\r\n` and a lone CR stays `\r`. A hard break is a `replaced` segment that covers only the line ending and shows `\n`, so a reader tells the two apart by the kind of the segment. A line ending inside a code span is neither. A `replaced` segment shows it as a space, unless it becomes the one space that a code span trims from either end of its content, which no segment covers.

Each line of an `html` block and each content line of a `code` block has segments of its own, and no segment spans two lines. The fence lines of a fenced code block are not content, so no segment covers them. The last segment of a line ends after its line ending, or at the end of the source while the line has none. Indentation that the block or its containers strip stays outside every segment. A tab that they strip only in part becomes a `replaced` segment that shows one space for each column the tab keeps.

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

A writer keeps its operations small, by the rules that follow. An Update carries a new kind, new flags or new values. The ancestor entries of a Replace carry the new subtree sizes and range ends of records that are not segments. Every other change goes into the run of a Replace, such as a record that appears or disappears, a record whose start moves, or a segment whose end moves. A run never holds a block's root, so when the root's start moves, the writer removes the block and inserts it again.

An Update in the same patch and the ancestor entries carry their own changes, so only the records that appear, disappear or move decide where runs go. A record moves when its start moves, or when it is a segment and its end moves. A record that ends up under another parent disappears from its old parent and appears under the new one, even when its range stays the same. A writer places the runs in seven steps, and sends the Replaces of one block in document order, so that each index counts the records as the Replaces before it left them.

1. Ancestor entries name records only down to 63 levels below the root, so the subtrees that a run removes or inserts have their roots at most 64 levels below it. A record 64 levels below the root whose range end moves therefore counts as moving. A record deeper than that which appears, disappears or moves, or whose range end moves, makes its ancestor 64 levels below the root count as moving instead. An Update still changes a record at any depth.
2. A record that lies inside another record that appears, disappears or moves needs no run of its own.
3. The remaining records that appear, disappear or move form one group for each parent. A group's run reaches from its first record to its last, so a record that does not change goes out and back in only when it lies inside one of them, or between two of them.
4. A group whose parent lies inside another group's run gets no Replace, because that run already sends the parent again. Every other group gets one Replace.
5. A record that is not a segment and whose range end moves, but that no run holds and no ancestor entry names, still needs a Replace. For each such record with no other such record below it, a Replace with an empty run takes the index one past the end of its subtree, so that its ancestor entries name that record and every record above it.
6. A reader checks the ranges after each operation, as the `range` failure below describes. When a Replace would leave ranges that fail that check until a later Replace of the block puts them right, the two merge into one. Its parent is the deepest record that is or holds the parent of each Replace it merges, and its run reaches from the first of that record's children that holds a change of any of them to the last. A Replace whose parent is that record or lies inside that run merges into it too. A Replace with an empty run whose parent the merged Replace's ancestor entries name drops out, because those entries carry its change. The writer merges again until no Replace would fail the check.
7. A patch holds at most eight Replaces for one block. A reader moves the records after each run, so many runs spread through a long block would make its work grow faster than the block. When the steps give more, all of them merge in the same way, into one Replace.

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

A full replacement starts from an empty reply. It holds only Insert operations, followed by at most one Plain text from here. A reader builds the new reply aside and swaps it in whole.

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
| 5 | `item` | Bit 0 marks a task and bit 1 a checked task | |
| 6 | `code` | Bit 0 marks a fenced block | Values 0 and 1 reference the info string |
| 7 | `math` | | |
| 8 | `table` | | Value 0 is the number of columns |
| 9 | `row` | Bit 0 marks the header row | |
| 10 | `cell` | | Value 0 is the alignment, which is 0 for none, 1 for left, 2 for center and 3 for right |
| 11 | `thematic-break` | | |
| 12 | `html` | | |
| 32 | `text` | | |
| 33 | `replaced` | | Values 0 and 1 reference the text that the segment shows |
| 34 | `emphasis` | | |
| 35 | `strong` | | |
| 36 | `strikethrough` | | |
| 37 | `code-span` | | |
| 38 | `link` | Bit 0 marks an autolink | Values 0 and 1 reference the destination, and values 2 and 3 reference the title |
| 39 | `image` | | Values 0 and 1 reference the destination, and values 2 and 3 reference the title |
| 40 | `inline-math` | | |
| 41 | `inline-html` | | |

The `text` and `replaced` kinds are segments, so their subtree size is 1. A `thematic-break` has no children. An `html` block holds its lines as segments, like `code`, and an `inline-html` record holds the segments of the tag it covers. A reference is an offset and a length in bytes into the string pool, and the bytes it covers are valid UTF-8. A value that the table does not name is reserved. The bounds in the table bind the writer, and a reader does not reject a patch for a value outside them. A reader keeps a record of a kind that it does not know in its model, together with the record's subtree, because a later Update can give it a known kind. When it renders, it skips that subtree and shows the record's source range as plain text.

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

The platform holds the source text of the reply, the live generation, the last revision it applied and the blocks. It starts at generation 1 and revision 0 with no blocks. A reset gives it new source text and a newer generation, and it empties the model and sets the revision back to 0. Patches reach the platform in the order the core wrote them, so a snapshot covers every patch that arrived before it.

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

When a check fails, the platform keeps its model. If the patch is a full replacement that passed the header checks, the platform shows the reply as plain text and does not ask for another snapshot until the next ordinary patch arrives. Any other failed patch counts as ordinary, because a reader cannot trust the flags of a header that failed. The platform then asks for a snapshot, even when it already waits for one, because the failed patch may have been that snapshot.

The core serves at most one snapshot per revision, so a request can come back without a snapshot. If the platform still waits for one, it then shows the reply as plain text, and the next ordinary patch asks again, because the core has new input by then. If an earlier request already brought a snapshot, the empty answer changes nothing.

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

A line `request snapshot` follows when the consumer asks for a snapshot, and a line `plain text` follows when a full replacement failed and the consumer shows the reply as plain text. After an applied patch, the transcript writes a `replaced-input` line when the patch has flag bit 1, and a line such as `diagnostic replaced-input 4..5 value=0` for each diagnostic whose code it knows.

The model starts with a line such as `model generation=1 revision=3`. That line ends with `plain-text-from=12` when the generation has a Plain text from here, with `awaiting-snapshot` while the consumer waits for a snapshot, and with `plain-text` while it shows the reply as plain text. Each block follows as a line such as `block 7`, and each of its records follows on its own line, indented by two spaces for the block and two more for each level of depth. A record's line holds its name, its range such as `0..12`, then `flags=1` if its flags are not 0 and `values=2,0,0,0` if any of its values is not 0, reserved ones included. A `text` segment's line ends with its source text in quotation marks, and a `replaced` segment's line ends with its string in quotation marks. Neither shows its values. A `code` record shows `info="…"` instead of its values, and a `link` or an `image` shows `destination="…" title="…"`. A record of an unknown kind shows as `unknown kind=200 3..9` with its source text in quotation marks and without its flags or values, and its subtree does not appear.
