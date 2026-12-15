# Math

This document designs TeX math in rork-markdown, from the parser to what each platform draws, reads aloud and copies. It is a proposal, and the steps in [Steps](#steps) build it. It builds on three pieces of work in review: the text engine that [TextEngine.md](TextEngine.md) designs in [#76](https://github.com/rorkai/rork-markdown/pull/76), the display list that [DisplayList.md](DisplayList.md) specifies in [#78](https://github.com/rorkai/rork-markdown/pull/78), and the first formula parser in [#82](https://github.com/rorkai/rork-markdown/pull/82).

It is written for a reader who knows TeX and how math fonts work but does not know this repository. Each section states a decision and the alternatives it rejects. Every observation of another project or of a platform carries the date it was made.

## Summary

| Area | Decision |
| --- | --- |
| [Syntax](#syntax) | `$…$`, `$$…$$`, `\(…\)`, `\[…\]` and fenced code blocks whose info string is `math`, on by default. A single `$` follows Pandoc's rule, and its closing `$` must not come right before an ASCII letter or the start of a shell variable either. |
| [Streaming](#streaming) | A formula that opens with `$$`, `\(` or `\[` typesets as it streams. A single `$` hides the text after it until it closes, for at most 64 UTF-16 code units. |
| [TeX subset](#the-tex-subset) | The commands that KaTeX supports, delivered in tiers by how often replies use them. |
| [Errors](#errors) | A command or token that cannot be typeset shows as its source in an error color, and the rest of the formula typesets. |
| [Parser and patches](#parser-and-patch-format) | Display math is a block in any container. The `math` and `inline-math` records carry their delimiter and whether they are still open. |
| [Math lists](#math-lists) | A new crate, `rork-markdown-math`, parses TeX into TeX's math lists and writes MathML and the accessibility tree. It has no dependencies and builds for WebAssembly. |
| [Layout](#layout) | A `math` module of the layout crate typesets math lists into the display list with the OpenType MATH table, by the rules of TeX's Appendix G as MathML Core states them for OpenType fonts. |
| [Font](#the-math-font) | STIX Two Math 2.13, under the SIL Open Font License, 838,652 bytes. iOS uses the copy that the system ships, and Android and the web bundle it. |
| [Drawing](#drawing) | iOS and Android draw a formula from the display list like any other text. The web writes MathML Core. |
| [Accessibility](#accessibility) | VoiceOver reads each formula as an `AXMathExpression`, TalkBack reads a spoken form, and the web exposes MathML. |
| [Selection and copy](#selection-and-copy) | A formula selects as one unit and copies as its TeX source with its delimiters. |
| [Before the new renderer](#before-the-new-renderer) | The TextKit renderer draws each formula's display list with Core Graphics into a text attachment, so math typesets before the Metal renderer ships. |

### Open decisions

| Decision | What settles it | Blocks |
| --- | --- | --- |
| The bound of the hold after a single `$` | Recorded streams of replies with prices and with math, replayed at the streaming rate | Step 1 |
| How the display list marks a formula and draws a diagonal stroke | Agreement on a run flag and a rectangle kind in [DisplayList.md](DisplayList.md) before its first release | Step 3 |
| Whether VoiceOver reads an `AXMathExpression` on an element of a custom view the way it reads MathML in Safari, and how a binomial reads, since `AXMathExpressionFraction` has no form without a bar | A check with VoiceOver on a phone | Step 4 |

## What readers see today

The parser in #82 recognizes all four delimiters, but only when a Rust caller creates it with `with_math`, and it recognizes display math only at the top level. Inside a quote or a list item, `$$` becomes an inline formula. While a formula waits for its closing delimiter, its source shows as text, and the platform cannot turn math on through the C ABI. The TextKit renderer shows an inline formula as its source in the style of a code span and a math block in the style of a code block, so a reader sees TeX, not math.

## What model replies contain

Two public collections of model replies were measured on 2026-12-15, to size the problems below with data instead of guesses.

| Measurement | Result |
| --- | --- |
| Formulas in 1,500 solutions of [OpenR1-Math-220k](https://huggingface.co/datasets/open-r1/OpenR1-Math-220k), written by DeepSeek R1 | 20,747 |
| Their delimiters | 14,153 `$`, 3,622 `\(`, 1,619 `$$` and 1,353 `\[` |
| Length of an inline `$` formula in UTF-16 code units | 8 at the median, 59 at the 95th percentile, 119 at the 99th and 692 at most |
| Length of a display formula | 65 at the median, 665 at the 99th percentile and 1,434 at most, in at most 28 lines |
| Display formulas that hold a blank line | 2 of 2,972 |
| Replies with `$$` that hold one that never pairs | 8 of 664 |
| Distinct commands, and the share of formulas that use only commands in KaTeX's support table | 168, and 99.97%. The six others use `\varangle`. |
| Formulas that use only the 100 most frequent commands | 98.7% |
| Inline `$` formulas whose closing `$` an ASCII letter follows, as in `$n$th` | 8 of 14,153 |
| `$` followed by a digit in 12,783 replies of [magpie-ultra-v1.0](https://huggingface.co/datasets/argilla/magpie-ultra-v1.0) outside its math category, outside code | 1,509, and none of them pairs into a formula under the rule in [Prices and shell variables](#prices-and-shell-variables) |

KaTeX's support table was read at version 0.19.1. Models differ in what they write. OpenAI's Model Spec of 2025-12-18 asks for `\(…\)` and `\[…\]` ([Model Spec](https://model-spec.openai.com/2025-12-18), read 2026-12-15), the replies above use `$` for two thirds of their formulas, and a public report shows Gemini's renderer reading text between two prices as `$` math ([report](https://discuss.ai.google.dev/t/bug-markdown-parsing-issue-dollar-signs-trigger-incorrect-inline-math-rendering/127301), read 2026-12-15). A chat renderer therefore needs both families of delimiters.

## Syntax

### Delimiters

| Delimiter | Kind |
| --- | --- |
| `$…$` | Inline math |
| `\(…\)` | Inline math |
| `$$…$$` | Display math |
| `\[…\]` | Display math |
| A fenced code block with the info string `math` | Display math |

`$$` and `\[` at the start of a line open a display formula that is a block of its own. In the middle of a line they open a display formula inside the paragraph, which takes a centered line of its own, as TeX, Pandoc and KaTeX's auto-render treat `$$` (2026-12-15). Display math may span lines, but a blank line ends a `$$` or `\[` formula that has not closed, and the formula shows as text. A math fence ends as any fenced code block does. A stray `$$` then pairs with nothing, instead of with the opener of the next formula, which would turn every formula after it into text and the text between them into math. In the measurements, 8 of the 664 replies with `$$` hold one that never pairs, and only 2 of 2,972 display formulas hold a blank line.

With math on, `\(` and `\[` open formulas instead of escaping a parenthesis or a bracket, as Pandoc's `tex_math_single_backslash` does ([Pandoc manual](https://pandoc.org/MANUAL.html), 3.14, read 2026-12-15). A `\(` or `\[` that never closes falls back to the escape, so the text shows `(` or `[`.

GitHub and GitLab render fenced code blocks with the info string `math` as display math (2026-12-15), so the parser does too. Fences with `latex` or `tex` stay code, because a reply that fences TeX means to show its source. GitHub's `` $`…`$ `` form is left out, because it is GitHub's own and the measured math solutions never use it.

### Prices and shell variables

A single `$` opens an inline formula only when all of these hold.

- A character other than whitespace follows the opening `$`.
- A character other than whitespace comes before the closing `$`, and neither an ASCII letter or digit, `_`, `{` nor `(` follows it.
- Both lie on the same line.
- Neither `$` is part of `$$`, and no backslash escapes either one.

A closing `$` at the end of what has arrived waits for the next character, or for the end of the reply, before it closes, because that character decides both checks.

The two checks for whitespace and the ban on a digit after the closing `$` are Pandoc's rule ([`tex_math_dollars`](https://pandoc.org/MANUAL.html#extension-tex_math_dollars), 3.14, read 2026-12-15), which keeps `$5 and $10`, `$5-$10` and `${VAR}` as text. The other conditions are this design's. Pandoc 3.14 still turns `$HOME/$USER` into the formula "HOME/", and the ban on an ASCII letter after the closing `$` keeps it text. Shell names are ASCII, so prose in other scripts may follow a formula directly, as in `取$x$为正数`. The ban on `_`, `{` and `(` does the same for `${HOME}/${USER}` and `$(pwd)/$(ls)`, which start their next variable or command substitution right after a `$`. The bans cost `$n$th` and `$A$s`, which show as text, in 8 of 14,153 formulas in the measurements, and no formula there has `_`, `{` or `(` after its closing `$`. remark-math's micromark extension has no such rule and turns `$5 and $10` into math (micromark-extension-math 3.1.0, 2026-12-15), and Open WebUI asks for whitespace, punctuation or CJK text on the outer side of both delimiters ([katex-extension.ts](https://github.com/open-webui/open-webui/blob/main/src/lib/utils/marked/katex-extension.ts), v0.14.0, read 2026-12-15), which also rejects a letter or a digit right before the opening `$`.

Outside math, `\$` is a literal dollar sign. Inside a formula it is TeX's `\$`, and it does not close the formula. Code spans and code blocks keep their dollars as text.

### Where math appears

An inline formula can stand wherever inline content can, which includes headings, table cells, link text and emphasis.

A display block can stand wherever a fenced code block can, at the top level and inside quotes and list items at any depth. Its lines continue its container the way a fenced code block's lines do, without lazy continuation, and the container's markers on each line stay outside the formula. It interrupts a paragraph, as a code fence does, except that a `$$` or `\]` at the start of a line closes a display formula that the paragraph holds open before it opens anything. A display block that a blank line or its container ends before its closing delimiter shows as text.

A table cell splits at an unescaped pipe before its inline content is read, as the GitHub Flavored Markdown spec requires ([GFM 0.29](https://github.github.com/gfm/#tables-extension-), read 2026-12-15), so `$|x|$` splits the cell. Written as `\|`, the pipe reaches TeX as `|`, as GFM treats it inside a code span. TeX's double bar is then `\Vert`. micromark keeps the backslash instead, so its `\|` becomes a double bar (micromark-extension-math 3.1.0, 2026-12-15), but that departs from the spec.

### Precedence

A formula's content is opaque, like a code span's. Emphasis, links, character references and backslash escapes do not apply inside it, so `$a*b*c$` keeps its asterisks for TeX. A formula binds as tightly as a code span. Whichever of the two opens first wins, and a bracket inside a formula does not close a link.

### Turning math on and off

Math is on by default in the platforms' views, because the library renders chat replies and the guard on `$` kept every price in the measurements as text. An app can turn math off, or turn off only the single `$`. The Rust parser keeps CommonMark's behavior unless its caller asks for math, so the conformance checks run unchanged.

```rust
let parser = Parser::with_math(MathSyntax::Standard);
```

```swift
Markdown(reply).markdownMathSyntax(.withoutSingleDollar)
```

The C ABI's call that creates a parser takes the same choice, and Kotlin takes it as an option of the renderer. The names follow each platform's guidelines, as [TextEngine.md](TextEngine.md#public-api-conventions) lists them.

## Streaming

A formula does not show its raw TeX while it streams, except in three cases. A single `$` formula can outlast its hold, a formula can pass the length limit, and a formula can end without its closing delimiter. Two rules make that work, one for the delimiters that only math uses and one for the single `$`.

`$$`, `\(`, `\[` and a math fence open a formula as soon as they arrive. No price or shell variable starts with them. The core sends the formula's record at once with its open flag set, and the formula typesets from the text that has arrived. The core holds back a control word at the end of an open formula until a character that is not a letter arrives, so `\fr` never shows on its way to `\frac`. It holds back a trailing `$` or backslash that may begin the closing delimiter the same way. A group, an environment or a `\left` that has not closed is closed at the end of what arrived, and an argument that has not arrived lays out as empty. While `\frac{a+b}{` streams, the reader sees a+b over a fraction bar with nothing below it, and the denominator fills in. The formula grows in place, and its height changes only as its own content grows.

A single `$` waits, because a price looks like a formula until its line goes on. The core hides the text after the opening `$` until a valid closing `$` arrives, a `$` arrives that cannot close it, its line ends, or 64 UTF-16 code units have arrived after it. Then it shows either the formula or the text. In the measurements, 95.6% of inline `$` formulas closed within 64 code units, and 99.2% within 128. Replies stream 300 to 530 characters per second in updates about 80 ms apart ([Engineering.md](Engineering.md#performance)), so 64 code units arrive in two or three updates, within about 210 ms. If the bound passes first, the text shows, and a closing `$` that arrives later on the same line still turns it into a formula, which replaces its text once.

Three other behaviors were rejected.

- Showing the text after `$` while it waits, as #82 does, flashes the source of every formula that arrives across two updates and then changes the width of its line. markstream-vue shows the source until a formula completes ([docs](https://markstream.simonhe.me/use-cases/incomplete-markdown-renderer), 2.0.38, read 2026-12-15).
- Waiting for the end of the line holds back a paragraph that is one long line, which is common in replies, for as long as the line takes to stream.
- Leaving the single `$` off by default, as MathJax, KaTeX's auto-render and Streamdown do (2026-12-15), shows the source of two thirds of the formulas in the measurements.

When the reply finishes, or a blank line, the formula's paragraph or its container ends it, a formula without its closing delimiter shows as the Markdown around it would show it, which is its source for `$` and `$$` and an escaped parenthesis or bracket for `\(` and `\[`. A delimiter that never closes is more often a stray `$$` than a formula that was cut off, and treating it as math would typeset the rest of the reply. An unclosed `$$` in remark-math does exactly that (micromark-extension-math 3.1.0, 2026-12-15).

A formula longer than 8,192 UTF-16 code units shows as its source text from then on. That is more than five times the longest formula in the measurements, and it bounds the work of an open formula, which lays out whole again on each append.

## The TeX subset

The commands that KaTeX supports are the reference, from its [function list](https://katex.org/docs/supported) and [support table](https://katex.org/docs/support_table) (KaTeX 0.19.1, read 2026-12-15). They cover 99.97% of the formulas in the measurements, and they are what readers of chat replies already see rendered on the web. The subset arrives in tiers by how often replies use each command. The first tier covers the 168 commands that the measurements found and the families they belong to.

- Letters, digits, operators, relations, arrows and punctuation, by their Unicode math class, with Greek letters and their variants.
- Fractions and binomials, such as `\frac`, `\dfrac`, `\tfrac`, `\cfrac` and `\binom`, and roots with `\sqrt[n]{…}`.
- Scripts, primes, and big operators with `\limits` and `\nolimits`, including named operators such as `\sin`, `\lim` and `\operatorname`.
- Delimiters that grow with `\left`, `\middle` and `\right`, and fixed sizes from `\big` to `\Bigg`.
- Accents and wide accents, `\overline`, `\underline`, `\overbrace`, `\underbrace`, arrows over and under content, `\overset`, `\underset`, `\stackrel` and `\not`.
- Alphabets and text, such as `\mathbb`, `\mathcal`, `\mathfrak`, `\mathbf`, `\boldsymbol`, `\mathrm`, `\text` and `\textbf`, and the style commands from `\displaystyle` to `\scriptscriptstyle`.
- Spacing, such as `\,`, `\;`, `\!`, `\quad` and `\qquad`.
- The `matrix` family, `cases`, `array`, `aligned`, `align`, `gathered`, `gather`, `split` and `equation`, with `\\`, `&`, `\hline` and `\tag`. `\label` is accepted and has no effect, so formulas copied from papers typeset.
- `\boxed`, `\pmod`, `\bmod` and `\mod`.

The second tier adds `\newcommand` and `\def`, the `\cancel` family, colors and chemistry with `\ce` and `\pu`. A macro lives only in the formula that defines it, so each formula typesets without the formulas before it, as streaming and reuse of a closed formula need. Colors map to color roles that the platform resolves, so `red` follows dark mode and Increase Contrast, and `black` and `white` take the text color. Until the second tier, a color command typesets its content in the text color. KaTeX's commands that link or load content, `\href`, `\url` and `\includegraphics`, and its commands that write HTML stay out.

The command table maps each command that stands for a character, such as `\alpha` or `\leq`, to that character and its math class. Commands that take arguments or open environments, such as `\frac` and `\begin{matrix}`, are written by hand in the crate's parser with their argument rules. A generator writes the command table from pinned public data, the W3C's [`unicode.xml`](https://www.w3.org/2003/entities/2007xml/unicode.xml), which lists 2,480 characters with their LaTeX names, and Unicode's [`MathClass-15.txt`](https://www.unicode.org/Public/math/revision-15/MathClass-15.txt) for classes (both read 2026-12-15). The generator follows `make tables`, which pins each file by SHA-256, and `NOTICE` records each license.

Three limits bound the work of one formula, whatever its input. Its source holds at most 8,192 UTF-16 code units, its groups, scripts, fractions and environments nest at most 32 deep, and its macros expand at most 1,000 times, the limit that KaTeX and MathJax also use (2026-12-15). Because one expansion can repeat a long argument many times, expansion also produces at most 65,536 tokens and 65,536 UTF-16 code units of command names in total, counted before they are stored, which bounds the MathML and the spoken form as well. Layout produces at most 65,536 glyphs and rules for one formula, counted the same way, which bounds a delimiter that stretches over a tall matrix many times. A formula past a limit shows as its source text. KaTeX has no nesting limit, and 3,000 nested braces made it throw a `RangeError` even when told not to throw (KaTeX 0.19.1, 2026-12-15).

## Errors

A formula with an error still typesets. A command outside the supported subset shows as its name, such as `\foo`, in the error color, as KaTeX shows an undefined command and as MathJax does by default (2026-12-15). A token that cannot stand where it is, such as `&` outside an alignment, a `}` without its `{` or a `\right` without its `\left`, shows as its source in the error color, and layout goes on as if it were absent. A group or environment that a closed formula never closes is closed at its end without a mark, as while it streams, because a reader can do nothing with a red marker for a missing brace.

KaTeX turns a whole formula into red source for any error other than an undefined command (KaTeX 0.19.1, 2026-12-15). One typo then hides the formula, so this design marks only the token that failed.

The error color is a color role of the theme, which is the platform's red by default and follows dark mode and Increase Contrast. VoiceOver reads an error by its source.

## Parser and patch format

[PatchFormat.md](PatchFormat.md) changes in these ways. Version 1.0 is still a draft, so the changes need no new version.

- A `math` record can be a child of a `quote` or an `item` record, as a `code` record can, not only a block's root.
- Flag bit 0 of `math` and `inline-math` marks a formula that is still open. An Update clears it when the closing delimiter arrives.
- Flag bit 1 of `inline-math` marks display style, for `$$` and `\[` inside a paragraph.
- Value 0 of both kinds names the delimiter. It is 1 for `$`, 2 for `$$`, 3 for `\(`, 4 for `\[` and 5 for a fence.

A formula's segments cover its TeX content and nothing else. The delimiters, the fence lines and the markers of its containers stay uncovered. The lines of a display formula split into segments by the rules of a code block's lines, and a line ending inside an inline formula stays a text segment, which TeX reads as a space. In a table cell, `\|` becomes a `replaced` segment that shows `|`. The control word that the core holds back at the end of an open formula is not covered until it ends. A reader that knows nothing of math therefore shows the TeX content as text, which is today's behavior.

The single `$` is the first construct whose text the inline parser hides while it waits. Today a waiting construct shows the text after it as it is, and the hold is the one change to that rule. The fuzzer in [Testing.md](Testing.md#fuzzing) adds math to the syntax it generates, with dollars next to digits and letters, openers that never close and chunks that end inside a control word, and it checks that every way of cutting a reply into appends gives the model of one push.

## Math lists

A new crate, `rork-markdown-math`, reads a formula's TeX into TeX's own model, a math list, as Appendix G of The TeXbook describes it. A math list holds atoms of the classes ord, op, bin, rel, open, close, punct and inner, each with a nucleus, a superscript and a subscript, and generalized fractions, radicals, accents, groups bounded by `\left` and `\right`, style changes, spaces and alignments. Each node keeps the range of its source, so errors, selection and copy map back to the TeX. The crate applies TeX's rules that turn a bin atom into an ord at the start or the end of a list, after a bin, op, rel, open or punct atom, or before a rel, close or punct atom, so the prefix `x+` of a streaming formula spaces its `+` as TeX would.

The crate writes three things from a math list.

- MathML Core for the web, with the TeX source in an `annotation`.
- The tree that iOS turns into an `AXMathExpression`.
- The spoken form that TalkBack reads.

It is a crate of its own because the web's WebAssembly build needs it without the layout crate, the parser's append path never calls it, and it can be fuzzed alone. Like the core, it has no dependencies and forbids unsafe code. Parsing is linear in the length of the formula. An open formula is parsed again on each append, which the length limit bounds.

## Layout

A `math` module of the layout crate typesets math lists. It follows TeX's Appendix G as MathML Core states it for OpenType fonts, which gives exact layouts from the MATH table for fractions, radicals, scripts, limits and stretched operators ([MathML Core](https://w3c.github.io/mathml-core/), Editor's Draft of 2026-11-30, read 2026-12-15). Space between atoms follows TeX's table of thin, medium and thick spaces, and in script styles the spaces that the table puts in parentheses drop, as TeX does ([plain.tex](https://mirrors.ctan.org/macros/plain/base/plain.tex), read 2026-12-15). The OpenType MATH table provides constants, glyph variants and assemblies, and leaves classes, spacing and line breaking to the engine ([OpenType 1.9.1](https://learn.microsoft.com/en-us/typography/opentype/spec/math), read 2026-12-15).

### Fonts and glyphs

read-fonts parses the MATH table since version 0.45.0, including constants, italics correction, top accent attachment, math kerning and glyph assemblies, and the engine design already brings it into the layout crate (read-fonts 0.47.0, read 2026-12-15). HarfRust has no math API (HarfRust 0.16.2, read 2026-12-15), so the module picks size variants and builds assemblies itself. It still uses HarfRust for the `ssty`, `dtls` and `flac` features and for the text of `\text`, which shapes with the paragraph's text font and its fallback, so `\text{если}` reads like the text around it.

A Latin letter or a lowercase Greek letter maps to its italic character in the Mathematical Alphanumeric Symbols, and digits and uppercase Greek stay upright, as in TeX. `\mathbb`, `\mathbf` and the other alphabets map to theirs. The holes in that block map to Letterlike Symbols, as Unicode assigns them, such as U+210E for an italic h and U+211D for `\mathbb{R}`. The eight styles of TeX, display, text, script and scriptscript, each normal or cramped, set the size. The script sizes come from the font's `ScriptPercentScaleDown` and `ScriptScriptPercentScaleDown`, which are 70 and 55 percent in STIX Two Math, with `ssty` variants. Each size is a font instance of the math font, which the font provider serves like any other font, as [TextEngine.md](TextEngine.md#font-instances) describes.

### Output

Layout gives a box with a width, a height above the baseline, a depth below it and an italics correction, and the glyphs and rules inside it. The box enters the paragraph's display list without a new kind of content.

- The glyphs of each font instance and text style form a run whose glyphs have vertical offsets.
- Fraction bars, the bars of radicals, `\overline`, `\underline`, rules in arrays and the frame of `\boxed` are rectangles of the rule kind.
- Every run of a formula carries the text range of the formula's piece on its line and a flag that marks it as part of a formula, and the cluster of each of its glyphs starts at that range's start. A formula that does not break is one piece. A piece with no glyph of its own, such as `\boxed{\quad}`, gets a run that holds the math font's space glyph, so it still has a range and caret positions. A formula with no content, such as one whose content has not arrived or an empty math fence, adds no run.

A formula's runs can overlap, as a numerator does its denominator, so a line's runs go from left to right only as far as the formula as a whole. The geometry queries treat each piece as one cluster, whose caret positions lie at the left and right edges of its runs, and they widen a hit on any piece to the whole formula, whose range in the rendered text comes from its segments. Copying builds the formula's TeX from its segments, so a `\|` in a table cell copies as `|`, and takes its delimiter from its record. The flag and a rectangle kind for a diagonal stroke, which `\cancel` needs, are the two additions this design asks of [DisplayList.md](DisplayList.md) before its first release.

### Formulas in a paragraph

The line breaker sees an inline formula as pieces, with a break opportunity after each relation and binary operator at the formula's top level, where TeX, KaTeX and typst break inline math (2026-12-15). A break lies only where the pieces on either side have increasing, nonoverlapping ranges of the rendered text, so a macro whose expansion repeats its argument stays one piece. A formula is a left-to-right isolate in the paragraph's bidi analysis, so its pieces keep their order in a right-to-left paragraph. When a formula is taller or deeper than its line, the line box grows to hold it, so a fraction in a sentence never overlaps the line above. A piece wider than the whole line takes a line of its own and scrolls sideways there, as a wide display formula does.

A display formula is a paragraph of its own, centered, with the display spacing of the theme above and below it. One that stands inside a paragraph breaks the paragraph's lines before and after it, as TeX does. A display formula wider than the text width scrolls sideways in a view of its own, like a code card, and draws its glyphs the way a code card draws its text, as [TextEngine.md](TextEngine.md#code-blocks) decides. It never wraps and never shrinks. TeX does not break a display without the breqn package, KaTeX's documentation suggests scrolling, and MathJax 4 offers scrolling among its overflow modes (2026-12-15). Shrinking makes scripts unreadable on a phone. A `\tag` sits at the right edge of the text width, and moves below the formula when the formula leaves it no room, as amsmath places it.

Line breaking inside a display formula, as Microsoft Office and MathJax 4 can do (2026-12-15), was rejected for now. Its breaks move the alignment of `aligned` and `cases`, and no TeX-family engine does it by default.

### Streaming and reuse

An open formula lays out whole on each append, which the length limit bounds, and the engine's rule for where layout starts again takes the formula's start as the earliest change, because an append can change everything before it, as `\over` does. A closed formula keeps its box, so a new width only breaks lines again around it and places a `\tag` again. The module is a pure function of the math list, the font instances and the theme, like the rest of layout, and it runs in the same jobs on any thread.

## The math font

The library uses STIX Two Math 2.13 by default. It is licensed under the SIL Open Font License 1.1, and its OpenType file holds 838,652 bytes. Of the Unicode blocks of math characters that the table below counts, it lacks only nine keyboard arrows from U+21EB to U+21F3 and three symbols of Miscellaneous Mathematical Symbols A, none of which has a LaTeX name in the W3C's character table that [The TeX subset](#the-tex-subset) builds on. It covers the basic Greek and Cyrillic alphabets, and other letters of those scripts fall back as text does.

iOS and macOS ship this exact version as a system font ([Apple](https://developer.apple.com/fonts/system-fonts/), read 2026-12-15). On iOS 26.5 and 27.2 simulators, an app's `CTFontCreateWithName` returned `STIXTwoMath-Regular`, and `CTFontCopyTable` returned its 27,408-byte MATH table (2026-12-15). The iOS library therefore takes the font from the system and adds no bytes to an app. If a future iOS lacks it, formulas show as their source in the style of a code span, as they do today, and the iOS tests run on each new runtime. Android ships no math font ([fonts.xml](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/data/fonts/fonts.xml), read 2026-12-15), so the Android library bundles the same file, and every platform lays out with the same metrics. The web serves it as WOFF2 of 551,720 bytes, after `local("STIX Two Math Regular")` and `local("STIXTwoMath-Regular")`, the font's full and PostScript names, so an Apple device whose browser exposes the system copy downloads nothing. The OFL lets a font be compressed to WOFF without a new name when nothing else changes ([OFL FAQ](https://openfontlicense.org/ofl-faq/), read 2026-12-15). Its Reserved Font Name, "TM Math", rules out subsetting under the same name, so the library ships the file whole.

| Font | Look | License | OpenType bytes | Coverage that the measurement found |
| --- | --- | --- | --- | --- |
| STIX Two Math 2.13 | Times | OFL, Reserved Font Name | 838,652 | Every math block but 9 of 112 arrows and 3 of 48 symbols in Miscellaneous Mathematical Symbols A |
| New Computer Modern Math Book, from newcomputermodern 8.1.1 | Computer Modern, heavier strokes | GUST Font License | 1,432,068 | Every math block, 2 of 64 Cyrillic letters |
| Latin Modern Math 1.959 | Computer Modern | GUST Font License | 733,736 | 79 of 112 arrows, 26 of 256 supplemental operators, none of Miscellaneous Mathematical Symbols B |
| Noto Sans Math 3.000 | Sans serif | OFL, no Reserved Font Name | 479,308 | Every math block but 40 of 80 letterlike symbols, and no Cyrillic |
| Fira Math 0.3.4 | Sans serif | OFL, no Reserved Font Name | 179,840 | 3 of 256 supplemental operators |

The fonts were measured with fontTools on 2026-12-15. New Computer Modern Math is the strongest alternative. It looks like the Computer Modern of KaTeX's fonts, it is the default math font of typst and the base of MathJax 4's font (2026-12-15), it is maintained, and it has a bold math face. It would add 1.4 MB to every iOS app for each weight, and its license, the LaTeX Project Public License with a request to rename derived fonts, fits an Apache 2.0 library less simply than the OFL. Latin Modern Math has not changed since 2014 and lacks symbols that KaTeX supports. The sans serif fonts match the system text better, but readers expect the serif letters that KaTeX, MathJax and LaTeX draw, and Fira Math lacks much of the subset.

The theme names the math font, so an app can bring any font with a MATH table. STIX Two Math has no bold face, so under Bold Text formulas keep their regular weight.

## Drawing

iOS draws a formula with no path of its own. Its glyphs come from the shared atlas, which Core Text rasterizes from the system's STIX Two Math, and its rules are rectangles, as [TextEngine.md](TextEngine.md#drawing-on-ios) describes. Android draws the same display list once its renderer exists, with the bundled font.

The web keeps its text in the DOM, so it draws no display list. The math crate, compiled to WebAssembly with the core, writes MathML Core for each formula, with `display="block"` for display math and the TeX source in an `annotation` with the encoding `application/x-tex`, as KaTeX writes it (KaTeX 0.19.1, 2026-12-15). Chrome, Edge, Firefox and Safari render MathML Core (2026-12-15). MathML Core never breaks a line of math ([MathML Core](https://w3c.github.io/mathml-core/), read 2026-12-15), so the web splits an inline formula into one `math` element for each piece between break opportunities, as MathJax 4 does (2026-12-15), and the browser wraps it where the native layout would. Those pieces are hidden from assistive technology, and one complete `math` element for the formula, which only assistive technology reads, stands beside them. A display formula sits in a container that scrolls sideways.

## Selection and copy

A formula is one unit for selection. The caret stops before it and after it, never inside, and a selection that touches part of a formula covers all of it, as KaTeX's copy-tex extension widens a selection (KaTeX 0.19.1, 2026-12-15).

Copying gives each formula as its TeX source with the delimiters the reply used, such as `$x^2$` or `\(x^2\)`, so a paste into a Markdown editor or a chat keeps the math. A display formula keeps its lines, without the markers of its containers, and a fenced formula copies as a fence with the info string `math`, made of more backticks than any run of backticks in its content. A selection of one formula alone copies with its delimiters too, as copy-tex does. Copying MathML as rich text is left out of this design.

On the web, the browser would copy the characters of the MathML, so Firefox pastes (x+y)/2 as "x+y2" ([bug 1277701](https://bugzilla.mozilla.org/show_bug.cgi?id=1277701), open on 2026-12-15). The web build handles the copy event and writes the same text as the native platforms.

## Accessibility

On iOS, each formula is an accessibility element of its own, in reading order, and a paragraph that holds inline formulas splits into elements for its runs of text and its formulas. A formula's element conforms to `AXMathExpressionProvider` and returns an `AXMathExpression`, which the Accessibility framework offers from iOS 18.2 on (iPhoneOS 27.3 SDK, read 2026-12-15). Its classes follow MathML, so the math list maps onto them directly.

| Math list | `AXMathExpression` |
| --- | --- |
| An ord atom of a letter, a number or an operator | `AXMathExpressionIdentifier`, `AXMathExpressionNumber`, `AXMathExpressionOperator` |
| Text from `\text` | `AXMathExpressionText` |
| A list or a group | `AXMathExpressionRow` |
| A fraction | `AXMathExpressionFraction` |
| A root | `AXMathExpressionRoot` |
| Scripts, and limits on a big operator | `AXMathExpressionSubSuperscript`, `AXMathExpressionUnderOver` |
| `\left` and `\right` | `AXMathExpressionFenced` |
| An alignment or a matrix | `AXMathExpressionTable`, with its rows and cells |

VoiceOver then speaks and brailles the formula in the reader's language and lets the reader move through its structure, as it does for MathML on the web ([Apple](https://support.apple.com/guide/iphone/use-voiceover-in-apps-iphe4ee74be8/ios), read 2026-12-15). The element's label holds the spoken form as well, for assistive technologies that read only the label. Whether VoiceOver reads the math expression of an element in a custom view as it reads MathML is the check that [Open decisions](#open-decisions) lists.

On Android, TalkBack reads a content description that the platform assembles from the math crate's spoken form. The crate emits it as tokens, such as the start of a fraction, "over" and a superscript, and the Android library turns them into words from its string resources, so another language needs no change to the core. English comes first.

On the web, screen readers read the MathML. VoiceOver with Safari reads it, NVDA has built in MathCAT since 2026.1, and JAWS reads it through MathCAT (2026-12-15).

Formulas scale with their text at every Dynamic Type size. Their colors are color roles, so dark mode and Increase Contrast apply. Nothing in a formula animates, and Smart Invert treats it as text.

## Before the new renderer

Until the layout module lands, the TextKit renderer keeps showing a formula's source in the style of a code span or a code block, as it does today. Step 1 changes it to show the formula's segments instead of the whole record's source, so it shows neither the delimiters nor a control word that the core holds back.

Once the layout crate typesets math, the TextKit renderer asks the core for each formula's box and display list through the C ABI and draws them with Core Graphics, the way [TextEngine.md](TextEngine.md#drawing-without-metal) draws a display list without Metal. An inline formula is one `NSTextAttachment` for each of its pieces, whose bounds are the piece's box with the baseline at the box's depth, so TextKit wraps it where the core's line breaker would. The attachments sit inside a left-to-right isolate, so they keep their order in a right-to-left paragraph. A piece wider than the line is an attachment whose view scrolls sideways. A display formula is a block as tall as its box's height and depth together, in a scroll view when it is wide, as code cards are today. TextKit already treats an attachment as one character. The renderer widens a selection that touches one piece to every piece of its formula, moves the caret and places a hit across the formula's whole span, and copies the formula as its source. The VoiceOver elements are the ones that [Accessibility](#accessibility) describes.

Math therefore reaches iOS before the Metal renderer ships. The layout and its tests serve both renderers, so only the attachment code goes away when TextKit leaves.

## Budgets

These budgets are set before anything is measured, as [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) sets the engine's.

| Budget | Bar |
| --- | --- |
| The core's appends with math on | Within the budgets of [Engineering.md](Engineering.md#performance) on `mixed`, `steps` and a new `math` document |
| Parsing and laying out the median formula of the measurements, 8 to 65 UTF-16 code units | At most 50 µs on an iPhone 17 Pro, off the main thread |
| One append to an open formula of 8,192 code units | At most 4 ms on the same phone, off the main thread |
| Binary size of the math crate and the layout module in a stripped arm64 app | At most 250 KB |
| Font bytes that an app carries | None on iOS, 838,652 on Android, and 551,720 on the web, downloaded only by a page with math and not by a browser that exposes the system copy |

## Tests

The parser's tests read a file of math examples in the format of the CommonMark spec, which covers each delimiter, prices and shell variables, containers, table cells and precedence. Every example also streams in every split into appends and must give the model of one push. The patch fixtures gain cases for the new flags and values, and the fuzzer generates math, as [Parser and patch format](#parser-and-patch-format) describes.

A corpus of formulas written for the repository uses every command of each tier, the letters that map to Letterlike Symbols, and letters that the math font lacks. For each formula, every prefix must parse and lay out without a panic, and the layout of the whole formula while open must equal its layout once closed when nothing was missing. A generator of TeX tokens fuzzes the math crate and the layout module with nesting at the limits.

Golden tests check layout in three ways.

- The Rust tests lay out the corpus with STIX Two Math, which `make` downloads at a pinned version and SHA-256, and compare each formula's box with the box that Firefox and Chromium give to the math crate's MathML in the same font. That checks the native layout and the web's output against each other and against two independent implementations of the same MATH algorithms.
- The Rust tests also draw each display list into an image with a rasterizer that only tests use, and compare it with a committed reference.
- The iOS pixel tests draw the corpus through the attachment path and later through Metal, and compare with references named by simulator and runtime, as [Testing.md](Testing.md#test-categories) requires.

The accessibility tests compare each formula's `AXMathExpression` with the expected tree, and the copy tests compare the text of selections across formulas. The demo app gains a `math` scenario that streams a reply with formulas in quotes, lists and tables, and with prices and shell variables in its prose. The benchmark gains a `stream-math` scenario.

## Steps

Math arrives in seven steps. Each is one or more pull requests, each can be verified on its own, and each leaves the library releasable.

1. Parser and patch format, after #82 merges. The delimiters and the guard, display math in containers, math fences, the hold after `$`, the open flag and the delimiter value, the option through the C ABI, Swift and Kotlin, the TextKit renderer showing a formula's segments, PatchFormat.md, the fixtures and the fuzzer.
2. Math lists. The new crate with its command table, limits, errors, MathML, accessibility tree and spoken form, the corpus and its fuzzing.
3. Layout. The `math` module of the layout crate, after the engine's layout step brings the font provider, the shaper and the display list, with STIX Two Math through the provider, the display list additions and the Rust golden tests.
4. iOS with TextKit. Attachments drawn with Core Graphics, selection and copy, the VoiceOver elements and the check on a phone, the demo scenario and the pixel tests.
5. iOS with Metal, together with the engine's drawing step, with wide formulas in their scroll views.
6. The web, with MathML, the font and the copy handler, once the web build exists.
7. Android, with the bundled font and TalkBack, once its renderer exists.

## Alternatives

Rendering each formula with KaTeX or MathJax in a web view would give their exact output, but each web view costs memory and lays out asynchronously, so a reply's height would change after it appears. Its text would sit outside the renderer's selection and VoiceOver order.

iosMath and its SwiftMath port typeset TeX natively on iOS from MATH data that they convert to property lists ([iosMath](https://github.com/kostub/iosMath), 2.5.0, and [SwiftMath](https://github.com/mgriebling/SwiftMath), 1.8.0, read 2026-12-15). They run only on Apple platforms, have no rules for a formula that is still streaming, and SwiftMath wraps between any two atoms.

typst's math layout reads the MATH table and breaks inline math where TeX does, but it lives in typst-layout, whose 28 dependencies include typst's whole library, rustybuzz and ttf-parser (typst-layout 0.15.1, read 2026-12-15). That would bring a second shaper and a second font parser next to HarfRust and read-fonts, and typst's math syntax is not TeX.

Drawing formulas into images would lose sharp text at every size, selection, VoiceOver's navigation and the colors of dark mode.

All of the math code is written for this repository, as [CleanRoom.md](CleanRoom.md) requires. Its sources are The TeXbook, the OpenType specification, MathML Core and Unicode's math data, and other renderers are studied only for their behavior.
