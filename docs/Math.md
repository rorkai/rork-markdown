# Math

This document designs TeX math in rork-markdown, from the parser to what each platform draws, reads aloud and copies. iOS typesets the first tier of its commands. The second tier, which holds macros, `\cancel` and chemistry, and math on the web and on Android are not built yet, and [Steps](#steps) gives their order. It builds on the text engine that [TextEngine.md](TextEngine.md) designs in [#76](https://github.com/rorkai/rork-markdown/pull/76), the display list that [DisplayList.md](DisplayList.md) specifies, and the first formula parser in [#82](https://github.com/rorkai/rork-markdown/pull/82).

It is written for a reader who knows TeX and how math fonts work but does not know this repository. Each section states a decision and the alternatives it rejects. Every observation of another project or of a platform carries the date it was made.

## Summary

| Area | Decision |
| --- | --- |
| [Syntax](#syntax) | `$…$` and `\(…\)` inline, and `$$…$$`, `\[…\]` and fenced code blocks whose info string is `math` as blocks that start a line. A single `$` follows Pandoc's rule with extra guards for prices and shell parameters. |
| [Turning math on](#turning-math-on-and-off) | Each platform takes a set of delimiters, whose empty value turns math off. Every delimiter is on by default wherever typesetting, copy and accessibility ship together, because Claude, Gemini and Llama write 88% to 98% of their formulas with a single `$`. |
| [Streaming](#streaming) | A formula typesets as it streams. Text after a single `$` that may be a price is marked in the patch, and the platform leaves it out of layout until 64 code units have arrived after it, the wait is decided, or 400 ms have passed. |
| [TeX subset](#the-tex-subset) | The commands that KaTeX supports, in tiers by how often replies use them, with TeX's own atom classes. Only the first tier is built. |
| [Errors](#errors) | A command or token that cannot be typeset shows as its source in the color of the formula, and the rest of the formula typesets. |
| [Parser and patches](#parser-and-patch-format) | Display math is a block in any container. A formula's identity is the source offset of its opening delimiter. Each state of a formula has one rendered text, with isolate characters around an inline formula. |
| [Math lists](#math-lists) | A new crate, `rork-markdown-math`, parses TeX into TeX's math lists and writes MathML and the accessibility tree. It has no dependencies and builds for WebAssembly. |
| [Layout](#layout) | A `math` module of the layout crate typesets math lists with the OpenType MATH table. TeX's rules decide every difference between TeX and MathML Core. |
| [Font](#the-math-font) | STIX Two Math 2.13 build 171, under the SIL Open Font License, at the size that matches its x-height to the text's. iOS uses the copy that the system ships, and Android and the web bundle it. |
| [Text engine](#requests-to-the-text-engine) | Eleven numbered requests to the engine and the display list. [TextEngine.md](TextEngine.md#math) accepts all of them, and [DisplayList.md](DisplayList.md) specifies the pieces and strokes of requests 5 and 6. |
| [Drawing](#drawing) | iOS and Android draw a formula from the display list like any other text. The web writes MathML Core with TeX's spacing. |
| [Accessibility](#accessibility) | VoiceOver and TalkBack read each formula's spoken form, and the web exposes MathML. |
| [Selection and copy](#selection-and-copy) | A formula selects as one unit and copies as its TeX source with its delimiters. |

## What readers see today

On iOS, a reply typesets its formulas by default, and they select, copy and read aloud as this design describes. Three kinds of formula show their source. One is a display formula with a `\tag` that starts a list item. The second is a formula whose paragraph, quote or list item also holds HTML, unless a code block or a table lies between the two. The third is a formula whose table cell also holds an image or HTML other than a `<br>`. Of the 4,255 replies with math in the [measurement of 2026-12-20](#how-the-replies-were-measured), at most 1 holds the second kind (2026-12-22). The web and Android do not draw math yet. A caller of the parser turns it on through `Parser::with_math` in Rust or the flags of `rmd_parser_create` in C.

With math off, a formula reads as ordinary Markdown, so `\(x\)` shows as (x), and `$a*b*c$` shows b in emphasis.

## What model replies contain

Public collections of model replies were measured on 2026-12-15, to size the problems below with data instead of guesses. Each counts answers that a model generated. The reference solutions of a math dataset, which people wrote, are kept apart as a corpus of notation.

| Source | Model | Replies | Formulas | `$` | `\(` | `$$` | `\[` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| OpenR1-Math-220k, generations | DeepSeek R1 | 1,457 | 32,919 | 1.2% | 82.5% | 0.6% | 15.7% |
| s1K 1.1 | DeepSeek R1 | 1,000 | 23,023 | 1.1% | 85.4% | 0.1% | 13.3% |
| s1K, Claude attempts | Claude 3.7 Sonnet | 1,000 | 28,771 | 89.8% | 0% | 10.2% | 0% |
| s1K, Gemini attempts | Gemini 2.0 Flash Thinking | 1,000 | 33,296 | 97.6% | 0.5% | 1.3% | 0.6% |
| magpie-ultra, math | Llama 3.1 405B | 2,217 | 293 | 87.7% | 0% | 1.7% | 10.6% |
| WildChat-4.8M | GPT-3.5, GPT-4, GPT-4o, GPT-4.1 and o1 | 12,313 | 2,115 | 2.3% | 66.2% | 0.9% | 30.5% |
| OpenR1-Math-220k, reference solutions | People | 1,500 | 20,698 | 68.2% | 17.5% | 7.8% | 6.5% |

No math fence appeared in any of them. Models differ in what they write, so a chat renderer needs both families of delimiters. OpenAI's Model Spec of 2025-12-18 asks for `\(…\)` and `\[…\]` ([Model Spec](https://model-spec.openai.com/2025-12-18), read 2026-12-15), which the GPT replies follow, while Claude, Gemini and Llama write the single `$`.

| Measurement | Result |
| --- | --- |
| Length of an inline `$` formula in UTF-16 code units, Claude and Gemini | 10 and 12 at the median, 62 and 83 at the 95th percentile, 113 and 152 at the 99th, 270 and 467 at most |
| Length of an inline `\(` formula, R1 generations | 8 at the median, 37 at the 95th percentile, 65 at the 99th, 196 at most |
| Length of a display formula, all generated replies | 46 to 84 at the median, 206 to 314 at the 99th percentile, 1,520 at most, in at most 31 lines |
| Display formulas that do not start a line | None of 3,641 `$$` formulas and 3 of 9,105 `\[` formulas in the generated replies, 15 of 2,972 in the reference solutions |
| Display formulas whose closing line goes on with text, as in `\] cubic centimeters.` | 19 in the generated replies, 11 of them Gemini's |
| Display formulas that hold a blank line | None in the generated replies, 2 in the reference solutions |
| Replies with an opener that never closes | `\(` in 4, `$$` in 6 and `\[` in 1 of the 1,457 R1 generations, `\(` in 11, `\[` in 4 and `$$` in 1 of the 1,000 s1K R1 answers, none in Claude's and Gemini's |
| Distinct commands | 125 for R1, 179 for Claude, 200 for Gemini |
| Formulas that use only commands in KaTeX's support table | 99.99% for R1, 100% for Claude, 99.91% for Gemini, whose 29 others misspell commands such as `\mathrms` |
| Formulas that use only the 100 most frequent commands of their source | 99.87% for R1, 98.47% for Claude, 97.35% for Gemini |
| Single `$` that starts a wait in 12,783 magpie-ultra replies outside math | 1,514, and none pairs into a formula |
| Single `$` formulas in the 12,313 WildChat replies | 49, of which one is a user name and the others are math |
| Dollar signs right after ASCII digits, with or without a space between, as in `100$` and `100 $`, in the WildChat replies of languages that write the amount before the sign | 1,972 signs in 604 replies, 970 of the signs in French replies. Two make one formula, and the others stay text. Pandoc's rule would make 70 formulas of them. |
| Math formulas in those replies that the ban on an ASCII digit before an opening `$` costs | None |

KaTeX's support table was read at version 0.19.1. Membership in it shows that a command exists in KaTeX, not that every environment and argument form typesets.

### How the replies were measured

| Source | Revision | Fields and sample |
| --- | --- | --- |
| [OpenR1-Math-220k](https://huggingface.co/datasets/open-r1/OpenR1-Math-220k) | `e4e141e`, Apache 2.0 | Rows 0 to 1,499 of the default split. The first entry of `generations`, from the end of `</think>` on, which 1,457 rows have. The reference solutions are `solution` of the same rows. |
| [s1K-claude-3-7-sonnet](https://huggingface.co/datasets/simplescaling/s1K-claude-3-7-sonnet) | `f56202c`, MIT | All 1,000 rows, `claude_attempt` and `gemini_attempt` |
| [s1K-1.1](https://huggingface.co/datasets/simplescaling/s1K-1.1) | `96c411f`, MIT | All 1,000 rows, `deepseek_attempt` |
| [magpie-ultra-v1.0](https://huggingface.co/datasets/argilla/magpie-ultra-v1.0) | `218cd0a`, no license stated | Rows 0 to 4,999, every assistant turn, split by `primary_tag` into Math and the rest |
| [WildChat-4.8M](https://huggingface.co/datasets/allenai/WildChat-4.8M) | `c827c6d`, ODC-BY | 76 windows of 100 conversations spread evenly over its 3,199,860 rows, every assistant turn, from 2023-04 to 2025-07 |
| WildChat-4.8M, languages that write the amount before the sign | `c827c6d`, ODC-BY | Of all 3,199,860 rows, the conversations whose conversation-level `language` field names a language whose default locale in [CLDR 49](https://github.com/unicode-org/cldr-json) writes the currency sign after the amount, or Portuguese, whose locale for Portugal does, 42 languages in all. Of their 1,595,542 assistant turns, the 29,923 that hold a `$` were read. CLDR was read 2026-12-19. Latin and Tsonga, which its JSON distribution leaves out, inherit its root format, which writes the sign first. |

The extraction first drops fenced code blocks and code spans. It then reads `\(…\)` anywhere, and `\[…\]` and `$$…$$` when they start a line after any indentation and container markers, each until its closing delimiter unless a blank line comes first. It reads the single `$` by the rules in [Prices and shell variables](#prices-and-shell-variables). A command is a backslash and ASCII letters. Lengths count the content without delimiters. Three counts come from passes of their own. The display formulas that do not start a line come from a pass that read `$$` and `\[` anywhere in a line, the display formulas that hold a blank line from a pass that let them run past blank lines, and the math fences from a pass over the text with its code blocks kept. The stream simulation in [Streaming](#streaming) cuts each reply into updates 80 ms apart at 300 and at 530 characters per second, and a frame is what a reader sees after an update. A character counts in the update that delivers it, and a formula counts as exposed only when a frame shows its source, so a formula whose closing `$` arrives in the update that passes the 64-unit bound is not exposed. The measurement of 2026-12-20 read the same sources again, with the 76 windows of WildChat-4.8M starting at row ⌊w × 3,199,860 / 76⌋ for w from 0 to 75, which hold 12,025 assistant turns. It took a reply's language from WildChat's conversation-level `language` field, and elsewhere counted a reply as another language when most of its letters outside `$` delimiters are not ASCII. The pass over languages that write the amount before the sign ran on 2026-12-19 and reads the original text of each reply with the parser itself, with every delimiter on, instead of the extraction above. It applies Pandoc's rule within each line, outside code and the formulas of the other delimiters.

## Syntax

### Delimiters

| Delimiter | Kind |
| --- | --- |
| `$…$` | Inline math |
| `\(…\)` | Inline math |
| `$$…$$` at the start of a line | Display math |
| `\[…\]` at the start of a line | Display math |
| A fenced code block with the info string `math` | Display math |

Display math is a block. `$$` and `\[` open it only at the start of a line, after the markers of its containers and at most three spaces of indentation, as a code fence opens. A line indented by four spaces stays what it would be without math, such as an indented code block. In the middle of a line they are text, and `\[` stays the escape of a bracket, so the shell's `$$` for its process ID, a price tier such as `($$) and ($$)`, and an escaped citation such as `\[1\]` never become math. Three or more dollar signs in a row are text. In the generated replies, every `$$` formula and all but 3 of 9,105 `\[` formulas start their line. TeX, Pandoc and KaTeX's auto-render also accept `$$` in the middle of a paragraph (2026-12-15), but that reading costs these false formulas and gains almost nothing in replies.

Display math may span lines, but a blank line ends a `$$` or `\[` formula that has not closed. A stray `$$` then pairs with nothing, instead of with the opener of the next formula, which would turn every formula after it into text and the text between them into math. No generated display formula holds a blank line. Text after the closing delimiter on the same line, as in `\] cubic centimeters.`, starts a paragraph after the formula. A math fence ends as any fenced code block does, so it holds blank lines, and without a closing fence it runs to the end of its container. It never falls back.

With math on, `\(` opens an inline formula instead of escaping a parenthesis, as Pandoc's `tex_math_single_backslash` does ([Pandoc manual](https://pandoc.org/MANUAL.html), 3.14, read 2026-12-15). A `\(` or `\[` that never closes falls back to the escape, so the text shows `(` or `[`.

GitHub and GitLab render fenced code blocks with the info string `math` as display math (2026-12-15), so the parser does too. Fences with `latex` or `tex` stay code, because a reply that fences TeX means to show its source. GitHub's `` $`…`$ `` form is left out, because it is GitHub's own and no measured reply uses it.

### Prices and shell variables

A single `$` opens an inline formula only when all of these hold.

- A character other than whitespace follows the opening `$`, and no ASCII letter or digit comes right before it. Nor does the rendered text show a character whose Grapheme_Cluster_Break is Prepend, such as U+0600 ARABIC NUMBER SIGN, right before it, because UAX #29 joins it to the `$` after it in one grapheme cluster. That covers a character that a character reference such as `&#x600;` shows, and one at the end of a code span, of emphasis or of a link's text, whose closing delimiters and destination show nothing.
- A character other than whitespace comes right before the closing `$`. None of an ASCII letter or digit, `_`, `{`, `(`, `@` or `#` follows it, and neither does a period followed by a digit.
- Both lie on the same line.
- Neither `$` is part of a longer run of dollar signs, and no backslash escapes either one.

A `$` that cannot close the formula that waits makes the opening `$` text, and it is then read as an opener itself, so `$5, while $x^2$ grows` keeps the price as text and typesets the formula.

The whitespace checks and the ban on a digit after the closing `$` are Pandoc's rule ([`tex_math_dollars`](https://pandoc.org/MANUAL.html#extension-tex_math_dollars), 3.14, read 2026-12-15). The other conditions are this design's. Against Pandoc's rule they cost the generated math replies 34 of the 59,249 single `$` formulas that Pandoc's rule finds there. Of those, 22 have a letter or digit right before the opening `$`, such as the units in `s$^{-1}$`, and 12 have a letter right after the closing one, as in `$n$th`. They also keep 14 false formulas in the GPT replies as text, which are PHP, jQuery and PowerShell code left outside code blocks and two prices written after their amount in Arabic. Shell names are ASCII, so prose in other scripts may surround a formula directly, as in `取$x$为正数`.

A closing `$` may be followed by `?`, `!` or `*`, although the shell's `$?`, `$!` and `$*` start that way. Math replies often end a question or bold text with a formula, as in `Is $x = 2$?` and `**odd $n$**`, and banning the three cost them 50 formulas, while it kept no false formula out of the replies outside math. `$HOME/$?` therefore typesets HOME/ as a formula, and a reply keeps it text with `\$` or a code span, as it would for Pandoc.

Many languages write the amount before the sign, as in `100$` and `100 $`. An ASCII digit right before a `$` keeps it from opening a formula, and whitespace right before it keeps it from closing one, so these prices stay text. In the WildChat replies of such languages, 2 of 1,972 dollar signs right after ASCII digits, with or without a space between, made one formula, while Pandoc's rule would make 70 formulas of them. The two come from one spacing. A sign after a space and before a character other than whitespace, as in `5 $.` or `5 $US`, opens a formula, and a later sign right after a digit on the same line, as in `10$`, can close it. One of the 604 replies holds it, so the rules keep it as a known limit. The ban covers ASCII digits only, and no measured reply writes a price with other digits, such as Arabic-Indic ones, before the sign.

| Text | Result |
| --- | --- |
| `$5 and $10`, `$5-$10`, `$5–$.99` | Text |
| `5$, 10$ and 15$`, `(100$) and (200$)`, `110$ and later 160$` | Text |
| `5 $, 10 $ and 15 $` | Text |
| `5 $. 10$` | The formula . 10 |
| `US$, HK$ and S$` | Text |
| `$HOME/$USER`, `${HOME}/${USER}`, `$(pwd)/$(ls)` | Text |
| `$@ and $# and $* and $!` | Text |
| `The shell's PID is $$ and its parent is $PPID` | Text |
| `It costs $5, while $x^2$ grows` | Text, then the formula x² |
| `Pay $5 if $x > 3$ holds` | Text, then the formula x > 3 |
| `the $n$-th term`, `Is $x = 2$?` | The formulas n and x = 2 |
| `the $n$th term`, `a rate in s$^{-1}$` | Text |
| `$HOME/$?` | The formula HOME/ |

The rules cost the measured replies almost nothing. Of the 31,482 replies of the [measurement of 2026-12-20](#how-the-replies-were-measured), 27,227 read the same with every delimiter on as with math off, 709 of which hold a dollar sign. One of the 4,255 that change holds no math, a list of players whose names include one between two dollar signs (2026-12-22).

remark-math's micromark extension has none of these guards and turns `$5 and $10` into math (micromark-extension-math 3.1.0, 2026-12-15). Open WebUI asks for whitespace, punctuation or CJK text on the outer side of both delimiters ([katex-extension.ts](https://github.com/open-webui/open-webui/blob/main/src/lib/utils/marked/katex-extension.ts), v0.14.0, read 2026-12-15), which rejects a letter or a digit on either outer side.

Outside math, `\$` is a literal dollar sign. Inside a formula it is TeX's `\$`, and it does not close the formula. Code spans and code blocks keep their dollars as text.

### Where math appears

An inline formula can stand wherever inline content can, which includes headings, table cells, link text and emphasis.

A display block can stand wherever a fenced code block can, at the top level and inside quotes and list items at any depth. Its lines continue its container the way a fenced code block's lines do, without lazy continuation, and the container's markers on each line stay outside the formula. It interrupts a paragraph, as a code fence does.

A table cell splits at an unescaped pipe before its inline content is read, as the GitHub Flavored Markdown spec requires ([GFM 0.29](https://github.github.com/gfm/#tables-extension-), read 2026-12-15), so `$|x|$` splits the cell. Written as `\|`, the pipe reaches TeX as `|`, as GFM treats it inside a code span. TeX's double bar is then `\Vert`. micromark keeps the backslash instead, so its `\|` becomes a double bar (micromark-extension-math 3.1.0, 2026-12-15), but that departs from the spec.

### Precedence

A formula's content is opaque, like a code span's. Emphasis, links, character references and backslash escapes do not apply inside it, so `$a*b*c$` keeps its asterisks for TeX. A formula binds as tightly as a code span. Whichever of the two opens first wins, and a bracket inside a formula does not close a link.

### Turning math on and off

Each platform takes the set of delimiters that are math. An empty set turns math off, so no case of the API names an absence.

```rust
let parser = Parser::with_math(MathDelimiters::ALL);
let without_dollar = Parser::with_math(MathDelimiters::ALL.difference(MathDelimiters::DOLLAR));
```

```c
#define RMD_PARSER_MATH_DOLLAR (1u << 0)
#define RMD_PARSER_MATH_DOUBLE_DOLLAR (1u << 1)
#define RMD_PARSER_MATH_PARENTHESES (1u << 2)
#define RMD_PARSER_MATH_BRACKETS (1u << 3)
#define RMD_PARSER_MATH_FENCE (1u << 4)
#define RMD_PARSER_MATH_ALL (RMD_PARSER_MATH_DOLLAR | RMD_PARSER_MATH_DOUBLE_DOLLAR | RMD_PARSER_MATH_PARENTHESES | RMD_PARSER_MATH_BRACKETS | RMD_PARSER_MATH_FENCE)

RmdStatus status = rmd_parser_create(RMD_PARSER_MATH_ALL, &parser);
```

```swift
public struct MarkdownMathDelimiters: OptionSet, Hashable, Sendable {
    public static let dollar: MarkdownMathDelimiters
    public static let doubleDollar: MarkdownMathDelimiters
    public static let parentheses: MarkdownMathDelimiters
    public static let brackets: MarkdownMathDelimiters
    public static let fence: MarkdownMathDelimiters
    public static let all: MarkdownMathDelimiters
}

Markdown(reply)
    .markdownMathDelimiters([.doubleDollar, .parentheses, .brackets, .fence])
    .markdownTextAttributes(AttributeContainer().foregroundColor(.indigo), for: .math)
    .markdownMathBlockStyle(CardMathBlockStyle())
```

```kotlin
public enum class MathDelimiter { Dollar, DoubleDollar, Parentheses, Brackets, Fence }

markdownView.mathDelimiters = MathDelimiter.entries.toSet() - MathDelimiter.Dollar
```

```ts
const renderer = new MarkdownRenderer({ mathDelimiters: ["double-dollar", "parentheses", "brackets", "fence"] });
```

`MathDelimiters` in Rust is a small set type with the constants above, `union`, `difference`, `contains` and `|`. `Parser::new` keeps CommonMark's behavior, so the conformance checks run unchanged, and `MathDelimiters::default()` is the empty set. The C function takes the flags in the argument that `rmd_parser_create` already has, returns `RMD_UNSUPPORTED` for a bit it does not know, and keeps math off for `0`. Swift adds `MarkdownInlineElement.math`, so the color of inline formulas goes through `markdownTextAttributes(_:for:)` like that of the other kinds of text. A `MarkdownMathBlockStyle` sets the color, the padding, the background and the border of display formulas and the space below them, as a `MarkdownCodeBlockStyle` does for code blocks. A color that an app sets for formulas applies in quotes and links too, and without one a formula has the color of the text around it. Swift has no option for the math font yet. It will be a modifier, `markdownMathFont(named:)`, that names a font with a MATH table. Kotlin and the web name the same font and colors in their themes. The names follow each platform's guidelines in [Engineering.md](Engineering.md#public-api).

Math follows the engine that lays out the text. Only the core typesets formulas, and it does so whether tiles or Metal draw them, so math is on with both. It stays off in a reply that TextKit lays out, which an app gets only by turning the core off through SPI. A parser that read math there would drop the delimiters of `$x$` and hide text after prices, with nothing to typeset it.

A parser keeps its delimiters for its whole life, so a view whose set changes reads its text again from the start. An app that keeps a `MarkdownDocument` passes the set when it creates the document, and the view that shows it ignores the set of its environment.

Rust and the C ABI take the set from Step 1 and default to the empty one, because they hand math records to a caller that typesets them itself. Kotlin and the web gain their options in the steps that typeset math there. Wherever math typesets, the default is every delimiter, `.all` in Swift, every entry in Kotlin and every name on the web.

| Replies, at 300 characters per second | Single `$` off | On, showing waiting text | On, as this design does |
| --- | --- | --- | --- |
| Claude, 1,000 math answers | 25,827 of 28,771 formulas show as source | Every formula typesets, 13,770 of them after their source showed | Every formula typesets, 863 of them after their source showed |
| Gemini, 1,000 math answers | 32,486 of 33,296 formulas show as source | 18,733 typeset after their source showed | 2,021 typeset after their source showed |
| Llama, 12,783 replies outside math | No change | No change | 1,031 waits hide text, for at most 240 ms each |
| GPT, 12,313 chat replies | 48 formulas show as source | One user name becomes a formula | One user name becomes a formula, and 495 waits hide text for at most 240 ms each |

Turning the single `$` off would show most formulas of three of the four model families as source. Turning it on costs short waits after prices and one false formula in the 25,096 Llama and GPT replies, so every delimiter is on by default, and an app whose model writes no single `$` leaves `dollar` out.

The syntax belongs to a parser for its whole life. Changing it creates a parser at a new generation, which reads the reply again from its start, so positions and formula identities from the old generation no longer apply.

## Streaming

A formula does not show its raw TeX while it streams, except in three cases. A single `$` formula can outlast its wait, a formula can pass a limit, and a formula can end without its closing delimiter.

`$$`, `\(`, `\[` and a math fence open a formula as soon as they arrive. The core sends the formula's record at once with its open flag set, and the formula typesets from the text that has arrived. Only `$$` waits for one more byte, both as the opener and as the closer, because a third dollar sign after it makes the run text. The core holds back a control word at the end of an open formula until a character that is not a letter arrives, so `\fr` never shows on its way to `\frac`. It holds back a trailing `$` or backslash that may begin the closing delimiter the same way, and the argument of a command that names something, such as `\begin{ali` or `\color{re`, until its closing brace or the end of its line arrives. A space or a tab at the end of what has arrived ends a control word, but an inline formula keeps holding a backslash before it, because its paragraph shows that space only once more text follows it. Once a formula's source passes the 8,192 code units of [Limits](#limits), it lays out as text, and the core holds nothing back but a partial closing delimiter. A group, an environment or a `\left` that has not closed is closed at the end of what arrived, and an argument that has not arrived lays out as empty. While `\frac{a+b}{` streams, the reader sees a+b over a fraction bar with nothing below it, and the denominator fills in.

An open formula changes only as its own content grows. A binary operator at the end of what arrived keeps its binary spacing, because TeX's rule that turns a bin atom at the end of a list into an ord applies only once that list has closed, whether it is a group such as `{a+}` or the whole formula, so nothing moves when an atom that keeps it binary arrives next. A rel, close or punct atom after it, as when `=` follows `a+`, turns it into an ord, as it would in a closed formula. An open display formula sits at the leading edge of the text width and moves to the center once it closes, so it does not shift left on every append as it grows.

A single `$` may be a price, which looks like a formula until its line goes on. The core does not hold the text back. It sends the text from an opening `$` on in an `inline-math` record whose waiting flag is set, until a valid closing `$` arrives, a `$` arrives that cannot close it, its line ends, or 64 UTF-16 code units have arrived after it, spaces and tabs at the end of the line included. A space or a tab right after the `$` ends the wait as soon as it arrives, because a `$` before whitespace does not open a formula. The record's segments show its source, `$` included, as [Rendered text](#rendered-text) describes, so the model stays a function of the text that arrived. A waiting record always ends the text that has arrived, so at most one record waits at a time.

The platform hides a waiting record by laying its paragraph out only up to the record's start, through the layout input that request 11 asks for. The hidden text then has no glyphs, no caret positions, no accessibility element and no part in a selection or a copy. The 64-unit bound governs while the reply streams. At 300 characters per second with an update every 80 ms, 64 units arrive within 240 ms of the record's first frame. The platform's cap of 400 ms from the record's first appearance leaves two update intervals for jitter on top of that, so it ends a wait only when the stream pauses or runs slower than about 160 characters per second. Tests drive the cap with an injected clock.

Each way a wait ends changes the paragraph's layout, geometry and accessibility together, because each gives the paragraph a new input, and the engine commits a paragraph's results for one input as one value, as [TextEngine.md](TextEngine.md#threading) describes.

- A patch ends the wait when a closing `$`, a `$` that cannot close it, the end of its line or the 64th code unit arrives, and so does a space or a tab right after the opening `$`. Its Replace changes the record, and the platform stops hiding it in the same input.
- Finishing a reply ends every wait through the patch of `rmd_parser_finish`. An app ends a canceled reply the way it ends a finished one, by setting `isComplete`, so a cancellation reaches the same call.
- The cap expires without a patch. The platform clears the input of request 11, which gives the paragraph a new input version as an append would, and the record lays out as the source that its segments show.
- A closing `$` that arrives after the cap expired typesets the formula, in place of the source that showed, in the patch that brings it.

A closing `$` that is the last character to arrive closes the formula at once, so a formula at the end of a sentence typesets even when the reply pauses there, as before a tool call. If the characters after it turn out to be ones that a closing `$` may not have after it, the formula falls back to text in the patch that brings them. A period followed by a digit can take two appends, so after `$5–$` and then `.` the formula stays, and a following `99` turns it back into text. Claude's and Gemini's replies hold 12 such cases next to 58,313 formulas. Text that the 64-unit bound has shown stays shown, and a valid closing `$` that arrives later on the same line still typesets the formula in its place.

| Replies, at 300 characters per second | Waits that hid text in a frame | Longest | Formulas that typeset only after their text showed |
| --- | ---: | ---: | ---: |
| Claude, 1,000 math answers | 13,794 | 240 ms | 863 of 25,827 |
| Gemini, 1,000 math answers | 18,761 | 240 ms | 2,021 of 32,486 |
| Llama, 12,783 replies outside math | 1,031 | 240 ms | None |
| GPT, 12,313 chat replies | 495 | 240 ms | None |

At 530 characters per second the longest wait is 160 ms, and 692 and 1,642 formulas typeset late. A bound of 96 code units would leave 317 and 896 formulas that typeset late at 300 characters per second, but would hide prices for up to 320 ms and leave the cap one update interval of margin. A bound of 128 would leave 148 and 513, and the 400 ms cap would govern instead of the bound.

Three other behaviors were rejected.

- Showing the text after `$` while it waits, as #82 does, flashes the source of 13,770 of Claude's and 18,733 of Gemini's formulas and then changes the width of their lines. markstream-vue defers a formula until it completes instead ([docs](https://markstream.simonhe.me/use-cases/incomplete-markdown-renderer), 2.0.38, read 2026-12-15).
- Waiting for the end of the line holds back a paragraph that is one long line, which is common in replies, for as long as the line takes to stream.
- Leaving the single `$` off by default, as MathJax, KaTeX's auto-render and Streamdown do (2026-12-15), shows the source of most formulas from Claude, Gemini and Llama.

When the reply finishes, or a blank line, the formula's paragraph or its container ends it, a formula without its closing delimiter falls back to what the Markdown would be without it, which is its source for `$` and an escaped parenthesis or bracket for `\(` and `\[`. A math fence never falls back. A display block falls back to the blocks its lines make when its opener is read as text, and the first of them keeps the block's id. If a delimiter row follows and the opener's line becomes the header row of a new top-level table, that table takes the next id after the paragraph that held the line, as any top-level table does when its header row showed as a paragraph first. In a reply that holds only `$$ | Price` and a line `---|---`, the formula's block gives way to a table with a new id. While the lines are read again, the opener's line makes a paragraph that takes the formula's id, and the table replaces that paragraph before any patch shows it. No reply in the [measurement of 2026-12-20](#how-the-replies-were-measured) has such a fallback. When the opener interrupted a paragraph that its lines continue once they are text, as with `Intro` followed by an unclosed `$$x`, that paragraph keeps its own id instead. A delimiter that never closes is more often a stray than a formula that was cut off, and treating it as math would typeset the rest of the reply. An unclosed `$$` in remark-math does exactly that (micromark-extension-math 3.1.0, 2026-12-15).

### Known gaps

Three behaviors while a reply streams are known and stay as they are, because each fix would cost more than the behavior costs a reader. The counts come from the 31,482 replies of the [measurement of 2026-12-20](#how-the-replies-were-measured), each pushed into the parser in updates of 24 characters with every delimiter on.

A wait that runs out at the 64-unit bound shows its text, but its `$` stays undecided, so the emphasis, links and other Markdown around it take effect only once something decides it, such as the line ending or a `$` that cannot close it. After `*Price $5* ` and 61 more letters, the wait is over and the emphasis runs on past its closing `*`, which shows as text, until the line ending settles it. Deciding the `$` when the wait runs out needs an inline scanner that can start again in the middle of a line. 43 replies show the difference. In 37 of them the `$` opens a formula later on the line, so the literal text is that formula's source, which reads better than the Markdown would.

A paragraph can stay hidden after its first line, as one that starts with `|` does until its next line shows whether a delimiter row makes it a table's header row. If that next line opens a display formula with `$$` or `\[` and would continue the paragraph if it were text, the paragraph stays hidden while the formula streams. Any other display opener, such as a math fence, closes the paragraph first, so the paragraph shows. After `| a |` and a line `$$x`, only the formula shows, as the first block. Once `$$` closes it, the paragraph shows as the first block, and the formula moves to a second block with a new id. Showing it sooner needs a copy of the paragraph's state that survives a fallback, without making a paragraph whose lines alternate with display openers quadratic to read. No reply shows this.

A display formula that `$$` or `\[` opens on a line that would continue a paragraph or a table if it were text is read twice. The paragraph or table stays open while the formula may still fall back, so once the closing delimiter arrives, the parser reads the formula's lines again after closing that block. The second read stays linear in the formula's length. On an Apple silicon Mac, an append of the closing `$$` and its line ending to a formula of 1,000 lines took 62 µs after a paragraph or a table and 0.6 µs after a blank line, and one of 100,000 lines took 6.5 ms against 20 µs (2026-12-20). Of the 12,392 formulas that `$$` and `\[` open in the measured replies, 7,695 come right after a paragraph and none right after a table. They read 21,011 lines again in all, and at most 122 in one reply.

## The TeX subset

The commands that KaTeX supports are the reference, from its [function list](https://katex.org/docs/supported) and [support table](https://katex.org/docs/support_table) (KaTeX 0.19.1, read 2026-12-15). They hold every command that the measured replies use, apart from misspellings, and they are what readers of chat replies already see rendered on the web. The subset arrives in tiers by how often the generated replies use each command. The first tier covers the commands they use and the families those belong to.

- Letters, digits, operators, relations, arrows and punctuation, with Greek letters and their variants.
- Fractions and binomials, such as `\frac`, `\dfrac`, `\tfrac`, `\cfrac` and `\binom`, and roots with `\sqrt[n]{…}`.
- Scripts, primes, and big operators with `\limits` and `\nolimits`, including named operators such as `\sin`, `\lim` and `\operatorname`.
- Delimiters that grow with `\left`, `\middle` and `\right`, and fixed sizes from `\big` to `\Bigg`.
- Accents and wide accents, `\overline`, `\underline`, `\overbrace`, `\underbrace`, arrows over and under content, `\overset`, `\underset`, `\stackrel` and `\not`.
- Alphabets and text, such as `\mathbb`, `\mathcal`, `\mathfrak`, `\mathbf`, `\boldsymbol`, `\mathrm`, `\text` and `\textbf`, and the style commands from `\displaystyle` to `\scriptscriptstyle`.
- Spacing, such as `\,`, `\;`, `\!`, `\quad` and `\qquad`.
- The `matrix` family and `array`.
- amsmath's `subarray` and `\substack`, which stack lines in script style, as under a big operator.
- amsmath's `cases` and mathtools' `dcases`, `rcases` and `drcases`.
- amsmath's alignments of lines, which are `aligned`, `align`, `split`, `gathered` and `gather`, and its `equation`.
- `\\` with or without a length in brackets, `&`, `\hline`, `\hdashline` and `\tag` in these environments. `\label` is accepted and has no effect, so formulas copied from papers typeset.
- `\boxed`, `\pmod`, `\bmod` and `\mod`.

amsmath's `equation` is a display of its own rather than an alignment. When an `equation` with one line is the whole of a display formula, that line is the formula's list, as if the environment were not there, and the line's `\tag` becomes the formula's tag. Anywhere else, and when `\\` splits it, the environment is set as `gathered`, as the lines of a display are.

The rows of `align` and `gather` and an `equation` get no automatic number, where LaTeX counts them through the document. The number of a row would depend on every formula before it in the reply, and most replies never refer to one. MathJax also leaves the numbers out by default, while KaTeX shows them (2026-12-22). Only a `\tag` shows a number.

A length in brackets after `\\` follows LaTeX. amsmath builds `cases` and its matrices other than `smallmatrix` on LaTeX's `array`, so in them and in an `array` a positive length deepens the row's strut by the length. The strut is an invisible box at the start of each row that sets the row's least height and depth, so the row is as deep as the deepened strut or its deepest cell, whichever is deeper. A cell that already reaches below the strut and the length together leaves the row as it was. Any other length is space below the row. amsmath's other environments, mathtools' cases and the lines of a display always put the whole length below the row. `\cr` takes no length, as TeX's `\cr` reads no argument.

amsmath's `cases` sets `\arraystretch` to 1.2 before its `array` and keeps it for the rest of the environment (amsmath 2.18f, read 2026-12-18), and LaTeX builds the strut of each `array` from the `\arraystretch` where the `array` starts (LaTeX's lttab.dtx 1.1v, read 2026-12-18). An `array` or a matrix other than `smallmatrix` anywhere inside `cases` therefore has the taller strut of `cases`, while mathtools' cases leave `\arraystretch` as it is. The math list records the `\arraystretch` where each alignment starts.

`\hdashline` at the start of a row draws a dashed horizontal rule, and `:` in the column specification of an `array` declares a dashed vertical rule, both as the arydshln package draws them (arydshln 1.76, read 2026-12-18). Its dashes and the gaps between them are 4 points long, 0.4 em in a 10 point document. A dashed rule starts and ends with half a dash and spreads the room left over evenly before, between and after its whole dashes. arydshln dashes a vertical rule down all the rows it crosses at once, and the layout dashes it row by row, as it draws a solid vertical rule, so the halves of two rows that touch join into whole dashes, and the dashes fall elsewhere along the rule than in LaTeX. Two rules side by side are `\doublerulesep` apart whether they are solid or dashed.

A horizontal rule spans the whole alignment. amsmath builds its matrices other than `smallmatrix` as an `array` between two `\hskip -\arraycolsep` (amsmath 2.18f, read 2026-12-18), so the `array` keeps the `\arraycolsep`, 0.5 em, at its outer edges and its rules span it, while the matrix's box leaves it out. A horizontal rule in such a matrix therefore reaches 0.5 em past each side of the box, under the delimiters of `pmatrix` and the others, as it does in LaTeX. The rules of `smallmatrix`, `cases` and amsmath's alignments of lines span their cells only.

`subarray` has one column, centered when its specification is `c` and aligned to the left otherwise, and `\substack` is a centered `subarray` (amsmath 2.18f, read 2026-12-20). Its cells are in script style, and a `&` in a row shows as an error, because there is only one column. amsmath puts the baselines of its rows as far apart as the two parts of `\atop` in script style and keeps the rows no closer than the least gap between those parts. Under LuaTeX it reads both from the math font's `StackTopShiftUp`, `StackBottomShiftDown` and `StackGapMin`, and so does the layout.

The second tier is not built yet. It adds `\newcommand` and `\def`, the `\cancel` family, colors and chemistry with `\ce` and `\pu`. A macro lives only in the formula that defines it, so each formula typesets without the formulas before it, as streaming and reuse of a closed formula need. A named color maps to a color role that the platform resolves, so `red` follows dark mode and Increase Contrast, and `black` and `white` take the text color. A hex color has no role, so its content takes the text color. Until the second tier, a color command typesets its content in the text color. KaTeX's commands that link or load content, `\href`, `\url` and `\includegraphics`, and its commands that write HTML stay out.

### Commands and atom classes

A command's atom class comes from TeX, not from Unicode. Unicode's [`MathClass-15.txt`](https://www.unicode.org/Public/math/revision-15/MathClass-15.txt) gives `-` and `*` the class Normal, `/` Binary and `:` Punctuation, while [plain.tex](https://mirrors.ctan.org/macros/plain/base/plain.tex) makes them bin, bin, ord and rel (both read 2026-12-15). The command table is therefore written for this repository from TeX's own definitions, and it records each command's character, its atom class and the other names of the same command, such as `\le` and `\leq`. These are facts read from the sources below. The table copies and translates none of their code, so it needs no `NOTICE` entry, which [CleanRoom.md](CleanRoom.md#adapting-code-under-its-license) asks for only when text is copied.

| Source | What the table reads from it | License |
| --- | --- | --- |
| plain.tex 3.1415926535 | The math codes of ASCII characters and the classes of plain TeX's symbols | Knuth's terms, which allow unlimited copying of the unmodified file |
| `fontmath.ltx` of the LaTeX base, release 2026-11-01, read in its source `fontdef.dtx` | LaTeX's math symbols and their classes | LaTeX Project Public License 1.3c |
| `amssymb.sty` of amsfonts 3.04 | The AMS symbols and their classes | LaTeX Project Public License 1.3c, with the fonts themselves under the SIL Open Font License |
| amsmath 2.18e | `\lvert`, `\rvert`, `\lVert` and `\rVert` | LaTeX Project Public License 1.3c |

The versions and licenses were read on CTAN on 2026-12-16.

- ASCII characters take plain.tex's math codes. `-` becomes U+2212 and `*` becomes U+2217, both bin, `/` and `|` stay ord, `:` is rel, `!` and `?` are close, and `'` is a prime.
- A command that stands for a character, such as `\alpha` or `\leq`, has one row. A character that several commands share, such as U+007C for `\vert`, `\lvert` and `\rvert`, has a row for each, because each has its own class.
- Commands with arguments or environments, such as `\frac` and `\begin{matrix}`, are parsed by hand with their argument rules.
- A character typed directly in a formula, such as `≤`, takes the class and limits of the command that the table marks as its canonical name, such as `\vert` for U+007C and `\int` for U+222B, and Unicode's math class only when no command names it. A typed ASCII character takes plain.tex's math code instead, and U+0338 crosses out the symbol before it as `\not` does. The tests check both spellings.

The W3C's [`unicode.xml`](https://github.com/w3c/xml-entities/blob/0f766d761eebd0908b4f2cfaa30cf9b06bdc79b0/unicode.xml) and MathClass-15 are not command dictionaries. The first lacks `\to`, `\neq` and `\iff`, swaps `\epsilon` and `\varepsilon`, and lists compound expressions and several names for one character (2026-12-15). `make check-math-symbols` compares the table with both files and with KaTeX's [`symbols.ts`](https://github.com/KaTeX/KaTeX/blob/v0.19.1/src/symbols.ts), at pinned versions, and fails unless every difference is in the committed `symbol-differences.txt`, so a reviewer decides each one when it first appears. That review gave `\models` U+22A7 MODELS, as `unicode.xml` does, where KaTeX's U+22A8 TRUE would read aloud as "true" (2026-12-17). The tests also check the atom class and the spacing of each command in the math list, apart from any drawing.

### Limits

These limits bound the work of one formula, whatever its input. A formula past a limit lays out its rendered text as ordinary text, so its TeX shows without delimiters, and a display formula's lines lay out like a code block's. While it streams it stays so for the rest of its parser's generation, so a reader never sees it flip between the two. Each display list names the formulas that show their source, and the platform marks each one that was still open, so the core shows its source in every later layout of that generation without reading it.

| Limit | Bound |
| --- | ---: |
| Source | 8,192 UTF-16 code units |
| Nesting of groups, scripts, fractions and environments | 32 |
| Macro expansions, as in KaTeX and MathJax (2026-12-15) | 1,000 |
| Tokens that expansion produces | 65,536 |
| UTF-16 code units of command names that expansion produces | 65,536 |
| Rows of one alignment | 1,024 |
| Columns of one row | 256 |
| Cells of one formula | 65,536 |
| Boxes, glyphs and rules that layout produces | 65,536 |
| Bytes of MathML for one formula | 1 MiB |

The three limits on expansion belong to the macros of the second tier. Each count is checked before the memory it measures is allocated. Rows are stored as they are written, so a short row next to a long one costs no padding. The longest measured formula, 1,520 code units, sits well inside these bounds. KaTeX has no nesting limit, and 3,000 nested braces made it throw a `RangeError` even when told not to throw (KaTeX 0.19.1, 2026-12-15).

## Errors

A formula with an error still typesets. A command outside the supported subset shows as its name, such as `\foo`, as KaTeX shows an undefined command and as MathJax does by default (2026-12-15). A token that cannot stand where it is, such as `&` outside an alignment, a `}` without its `{` or a `\right` without its `\left`, shows as its source, and layout goes on as if it were absent. A group or environment that a closed formula never closes is closed at its end, as while it streams.

KaTeX turns a whole formula into red source for any error other than an undefined command (KaTeX 0.19.1, 2026-12-15). One typo then hides the formula, so this design shows only the token that failed as source.

An error has the color of its formula, because the model made the mistake and a reader can do nothing with a red marker. The C API takes a text style of its own for errors, so another renderer can color them. VoiceOver reads an error by its source.

## Parser and patch format

[PatchFormat.md](PatchFormat.md) changes in these ways. Version 1.0 is still a draft, so the changes need no new version.

- A `math` record can be a child of a `quote` or an `item` record, as a `code` record can, not only a block's root.
- Flag bit 0 of `math` and `inline-math` marks a formula that is still open.
- Flag bit 1 of `inline-math` marks a single `$` record that still waits, as [Streaming](#streaming) describes.
- Value 0 of both kinds names the delimiter. It is 1 for `$` and 3 for `\(` in `inline-math`, and 2 for `$$`, 4 for `\[` and 5 for a fence in `math`.

Every change of an inline formula's flags comes with a change to its segments, so the patch that changes the flags always replaces segments too. A Replace either sends the record again with its new flags, as when the formula moves into an emphasis span that closes around it, or follows an Update of the flags with the record's new segments. An Update never comes alone. Closing a formula adds the U+2069 segment of its closing delimiter. Ending a wait in a formula turns the text segment of the `$` into the U+2066 segment and adds the U+2069 one. Deciding a `$` as text removes the record and inserts what the Markdown makes of its text, which can reach the records around it, as when `*Price $5*` becomes emphasis once its line ends. A wait that the 64-unit bound ends while its `$` is still undecided removes the record too, but leaves the Markdown around it as it was until the `$` is decided, as [Known gaps](#known-gaps) describes. A display formula's delimiters have no segments, so an Update clears its open flag, and its range end moves as [PatchFormat.md](PatchFormat.md) describes for any record.

### Rendered text

A formula's rendered text follows from its segments, as every record's does, and the display list, `text(in:)`, caret positions and copy all read that one text.

| State | Segments | Rendered text |
| --- | --- | --- |
| A single `$` that waits | Text segments over the whole record, the `$` included | Its source from the `$` on, which the platform leaves out of layout while it hides it |
| An open inline formula | A `replaced` segment over the opening delimiter that shows U+2066, then the content that has arrived, apart from what the core holds back | U+2066 and the content, with no U+2069 |
| A closed inline formula | The U+2066 segment, the content, and a `replaced` segment over the closing delimiter that shows U+2069 | U+2066, the content and U+2069 |
| A display formula, open or closed | The lines of its content that have arrived, apart from what the core holds back, split into segments as a code block's lines are | Those lines, with no isolate characters, because the formula is a block of its own. After the marker of a list item, the layout adds the isolates that an inline formula has in the same state |
| A formula that fell back | The records that the Markdown makes of its source | Their text, such as `$5` or `(` |

U+2066 is LEFT-TO-RIGHT ISOLATE and U+2069 is POP DIRECTIONAL ISOLATE, so the rendered text carries the isolate that bidi needs. An open inline formula needs no U+2069, because it always ends the text that has arrived. Both have the Grapheme_Cluster_Break value Control, so UAX #29 breaks grapheme clusters on both sides of them, and a combining mark after a formula, as in `$x$` followed by U+0301, never joins the formula's last character, in the engine or in Swift. A formula past a limit keeps the segments of its state.

The delimiters of a display formula, its fence lines and the markers of its containers stay uncovered. A line ending inside an inline formula stays a text segment, which TeX reads as a space. In a table cell, `\|` becomes a `replaced` segment that shows `|`. The control word or name that the core holds back at the end of an open formula is not covered until it ends.

### Formula identity

A formula's identity is the source offset of its opening delimiter, which is the start of its record's range. Appends only add text at the end of a reply, so the offset never moves, even when the records before it change, as when an emphasis span closes around the formula or a block above it turns into a list item. The identity holds for the parser's generation.

A formula ends when no record holds its offset after a patch, as when an unmatched opener falls back to Markdown, a wait ends in text or a blank line ends a display formula. The platform then drops what it keeps for that identity, which is the formula's accessibility element, its scrolling views, its scroll offset and the time its wait began.

Its box is cached apart from its identity, by its TeX content, its style, the math font, the font size and the paragraph's language, because a character that the math font lacks falls back by language. A formula with `\text` adds the paragraph's text font and its shaping features to its key, because `\text` shapes with them. An append to an open formula changes its content and so its box. A new Dynamic Type size, theme or math font changes the key of every box. Text around a formula moves the box but does not change it, so new surrounding metrics only break lines again. The tests check identity and geometry after every append of every split, including an unmatched opener that falls back to Markdown, a wait that ends in text, a wait whose cap expires before its closing `$` arrives, and an emphasis span that closes around a formula.

The fuzzer in [Testing.md](Testing.md#fuzzing) adds math to the syntax it generates, with dollars next to digits, letters and shell parameters, runs of dollars, openers that never close and chunks that end inside a control word or a name, and it checks that every way of cutting a reply into appends gives the model of one push.

## Math lists

A new crate, `rork-markdown-math`, reads a formula's TeX into TeX's own model, a math list, as Appendix G of The TeXbook describes it. A math list holds atoms of the classes ord, op, bin, rel, open, close, punct and inner, each with a nucleus, a superscript and a subscript, and generalized fractions, radicals, accents, groups bounded by `\left` and `\right`, style changes, spaces and alignments. Each node keeps the range of its source, so errors, selection and copy map back to the TeX. The crate applies TeX's rules that turn a bin atom into an ord at the start of a list, after a bin, op, rel, open or punct atom, or before a rel, close or punct atom, and at the end of a list once that list has closed, whether it is a group or the whole formula. `\dots` takes the dots that amsmath's `\dots` picks from the token after it (amsmath 2.18f, read 2026-12-18). They are centered on the math axis before a binary operator, a relation, an integral, `\not` or a command that amsmath marks for them, such as `\sum` and `\iff`, as in `a_1 + \dots + a_n`, and sit on the baseline before a comma and anything else.

The crate writes three things from a math list.

- MathML Core for the web, with the TeX source in an `annotation`.
- The tree that iOS can turn into an `AXMathExpression`.
- The spoken form that TalkBack reads and that iOS puts in an element's label.

It is a crate of its own because the web's WebAssembly build needs it without the layout crate, the parser's append path never calls it, and it can be fuzzed alone. Like the core, it has no dependencies and forbids unsafe code. Parsing is linear in the length of the formula. An open formula is parsed again on each append, which the length limit bounds.

## Layout

A `math` module of the layout crate typesets math lists by TeX's rules in Appendix G. The OpenType MATH table supplies the font parameters that TeX reads from its math fonts, glyph variants and assemblies, and leaves classes, spacing and line breaking to the engine ([OpenType 1.9.1](https://learn.microsoft.com/en-us/typography/opentype/spec/math), read 2026-12-15). Where TeX's rules need a parameter that has a MATH counterpart, the module takes the mapping that MathML Core uses for fractions, radicals, scripts, limits and stretched operators ([MathML Core](https://w3c.github.io/mathml-core/), Editor's Draft of 2026-11-30, read 2026-12-15).

TeX and MathML Core differ, and TeX decides each difference for native layout. Where TeX's rules assume the metric files of its own fonts, the module sets an OpenType font as XeTeX does ([xetex.web](https://github.com/TeX-Live/xetex/blob/master/source/texk/web2c/xetexdir/xetex.web), read 2026-12-17) and draws each accent with the character that unicode-math gives it ([unicode-math-table.tex](https://github.com/latex3/unicode-math/blob/main/unicode-math-table.tex), read 2026-12-17).

| Difference | TeX, which the native layout follows | MathML Core |
| --- | --- | --- |
| Script sizes | Stop at scriptscript, 55% in STIX Two Math | Shrink by 0.71 again past the second level, to 39% at the third |
| Space between atoms | TeX's table of thin, medium and thick spaces by atom class in chapter 18 of The TeXbook, with the entries that it puts in parentheses dropped in scripts | The operator dictionary's `lspace` and `rspace` |
| Line breaks in inline math | After a bin or rel atom at the top level, but not before another rel atom and not at the end | None |
| Italic correction | Added after a character that has no subscript, and a superscript moves right by its character's correction. An operator character takes none after it, and its subscript moves left by it, as XeTeX sets OpenType fonts | Never added after a character. Only the subscript of a large operator in display style moves left by it, and WebKit moves no superscript by it |
| Baseline drops of scripts | Only for a nucleus that is not a single character, taken from the font at the size of the scripts | For every nucleus, taken in WebKit from the font at the size of the nucleus |
| Operator characters | Centered on the math axis in every style | Centered only as a large operator in display style |
| Radical signs | A sign taller than the radicand needs splits its extra room above and below the radicand, so the rule sits at the sign's top | The rule sits the gap above the radicand, and the sign reaches below it |
| Accent height | Lowered by the smaller of the base's height and `AccentBaseHeight`, so an accent sits just over a lowercase letter | On top of the base |
| Accent position | The accent's top accent attachment over its character's, with a spacing accent such as `^` drawn as its combining mark, such as U+0302, and the arrow of `\overrightarrow` as U+20D7, as unicode-math draws them | Centered over the base, in the character that the MathML holds |
| Wide accents | The widest variant of the accent no wider than its base, as XeTeX takes it | The narrowest variant that covers the base, which widens the base's box |
| Scripts of an accented character | Attached to the character, so the accent does not raise a superscript | Attached to the accented base |
| Limits | The font's limit gaps under and over every op atom, such as `lim` and the base of `\overset` | The limit gaps under and over a large operator, and the underbar and overbar gaps elsewhere |
| Extensible arrows that the font cannot grow | STIX Two Math cannot grow `=` and U+21CC. A longer `\xlongequal` is a row of equals signs that overlap, as amsmath's `\arrowfill@` sets one, and the arrow of `\xrightleftharpoons` is its two harpoons, each grown by itself, as mathtools sets them | The glyph at its own size |
| Labels of extensible arrows | Limits of the arrow, placed with the font's limit gaps, as amsmath sets them | Placed with the font's gaps for a stack around a stretched operator |
| Delimiters | Rule 19 lets the delimiters of `\left` and `\right` fall short of the subformula by the smaller of 9.9% and half an em, and every delimiter is centered on the math axis | Cover the subformula, centered on the math axis, but WebKit sets a delimiter that is taller than the rest of its row, such as `\Bigg(`, up to 1.2 em above the axis |
| Delimiters of a fraction | `\binom` and its relatives take the `delim1` of Computer Modern in display style and its `delim2` otherwise, 2.39 and 1.01 em, because the MATH table has no counterpart of them | Cover the fraction |
| Glyph assemblies | Each joint overlaps by no more than its connectors allow, so an arrow grows in steps and can pass its size, as XeTeX builds it | One overlap for every joint, which reaches the size exactly, but WebKit draws the largest variant of `{`, `\|` and U+21D2 rather than their assemblies |

The web's MathML follows TeX in the first three rows, as [Drawing](#drawing) describes. The browser decides the other rows, which MathML has no attribute for. The web and the native platforms can therefore place a script or the letter after an italic one a few hundredths of an em apart, a limit, an arrow's label or a radical's rule up to half an em apart, and an accent half an em apart. The ends of a delimiter can sit a quarter of an em apart, and a delimiter that WebKit moves off the axis up to 1.2 em apart. WebKit showed each of the other rows on 2026-12-17, as [Tests](#tests) describes.

### Fonts and glyphs

read-fonts parses the MATH table since version 0.45.0, including constants, italics correction, top accent attachment, math kerning and glyph assemblies, and the engine design already brings it into the layout crate (read-fonts 0.47.0, read 2026-12-15). The module reads no math kerning, because TeX's rules have no step for it and MathML Core's layout of scripts does not read it either (2026-12-17). HarfRust has no math API (HarfRust 0.16.2, read 2026-12-15), so the module picks size variants and builds assemblies itself. It still uses HarfRust for the `ssty`, `dtls` and `flac` features, for the name of an operator such as `\sin`, whose letters shape as one run with the font's `math` script, and for the text of `\text`, which shapes with the paragraph's text font and its fallback, so `\text{если}` reads like the text around it. The text of a `\text` is an isolate of its own inside the formula, whose direction comes from its first strong character. `\textbf` takes the bold font that the platform gives for the paragraph, `\textit` its italic font, `\textsf` its sans serif font and `\texttt` its monospace font. A formula between dollar signs inside the text splits it into stretches that each lay out on their own.

The text sits at the paragraph's text size, scaled down in a script by the math font's script sizes, as TeX sets `\text` at the size of the words around it. A word inside a formula is then as large as the same word in the sentence, where the math font's size, 1.11 times the text's with the system font, would make it look like a different font. Each glyph of a formula's layout therefore names its font, the math font or a text font, and its own point size, which also leaves room for sizing commands later.

A character that the math font lacks, such as a letter of a script that STIX Two Math does not cover, sets in the paragraph's regular text font, and a cluster that this font cannot show either takes the font that fallback gives it, as a browser falls back from the math font for the characters of an `mi`. It sits at the math font's size in its style rather than at the text's, because it is a token of the formula like the letters around it, and WebKit, Gecko and Chromium set it at the token's size on the reference page (2026-12-18). The math font shapes the characters on either side of it apart from it, so `\operatorname{sinԱ}` keeps the shaping of `sin`. An accent, a delimiter or a radical sign that the math font lacks still shows the formula as its source, because its place comes from the `MATH` table's entries for its glyph. So does a character that the math font lacks whose grapheme cluster goes on into a symbol beside it, such as a Devanagari consonant and the vowel sign after it, because each symbol sets apart from the others and the text font would show the cluster in pieces. An operator name shapes its letters together, so a cluster inside it falls back whole.

A Latin letter or a lowercase Greek letter maps to its italic character in the Mathematical Alphanumeric Symbols, and digits and uppercase Greek stay upright, as in TeX. `\mathbb`, `\mathbf` and the other alphabets map to theirs. The holes in that block map to Letterlike Symbols, as Unicode assigns them, such as U+210E for an italic h and U+211D for `\mathbb{R}`. The eight styles of TeX, display, text, script and scriptscript, each normal or cramped, set the size. The script sizes come from the font's `ScriptPercentScaleDown` and `ScriptScriptPercentScaleDown`, which are 70 and 55 percent in STIX Two Math, with `ssty` variants. Each size is a font instance of the math font, which the font provider serves like any other font.

Math sits at the size of its text times the ratio of the text font's x-height to the math font's, so a lowercase x in a formula is as tall as one in the words around it. Core Text gives the system font an x-height of 0.526 em from 11 to 17 points and STIX Two Math one of 0.473 em, a ratio of 1.11 (macOS 27, 2026-12-16). At the same point size, math letters would otherwise look about 10% smaller than the text. KaTeX scales its math by 1.21 for its own fonts (katex.css 0.19.1, 2026-12-16).

### Output

Layout gives a box with a width, a height above the baseline and a depth below it, and the glyphs, rules and strokes inside it.

- The glyphs of each font instance and text style form a run whose glyphs have vertical offsets.
- Fraction bars, the bars of radicals, `\overline`, `\underline`, rules in arrays and the frame of `\boxed` are rectangles of the rule kind.
- The diagonal strokes of `\cancel`, `\bcancel` and `\xcancel`, which belong to the second tier, are lines with two end points and a thickness.
- Each piece of a formula on a line has an entry in the line's pieces, which request 5 describes.

A formula's runs can overlap, as a numerator does its denominator. The piece's box edges, not its glyphs, give its caret positions and hit area, so spacing, italics correction and an invisible `\quad` count. A formula with no content, such as one whose content has not arrived or an empty math fence, has no piece and no caret stop. A piece with rules but no glyphs, such as `\boxed{\quad}`, has a piece entry and no run.

### Formulas in a paragraph

The line breaker sees an inline formula as pieces between its break opportunities, which TeX's rules in the table above place, as KaTeX and typst also do (2026-12-15). A break lies only where the pieces on either side have increasing, nonoverlapping ranges of the rendered text and on a grapheme boundary of that text, so a macro whose expansion repeats its argument stays one piece, and `=` followed by U+0338 never splits. TeX weighs these breaks with penalties against the whole paragraph. The engine's breaker fills one line at a time, so it breaks before a formula rather than inside it, unless the formula would not fit on the next line either. A short formula then never splits across lines where TeX would have kept it whole.

A formula is a left-to-right isolate in the paragraph's bidi analysis, so its pieces keep their order in a right-to-left paragraph. When a formula is taller or deeper than its line, the line box grows to hold it, so a fraction in a sentence never overlaps the line above. A piece wider than the whole line takes a line of its own and scrolls sideways there, as a wide display formula does.

A display formula is a block of its own, centered once it closes, with the block spacing of the theme above and below it, so it needs no style of its own. While it is open, it starts at the start edge of the text width, so it keeps that edge as it grows rather than moving by half of each append. A display formula wider than the text width scrolls sideways in a view of its own, like a code card, as [TextEngine.md](TextEngine.md#math) describes under request 8. It never wraps and never shrinks. TeX does not break a display without the breqn package, KaTeX's documentation suggests scrolling, and MathJax 4 offers scrolling among its overflow modes (2026-12-15). Shrinking makes scripts unreadable on a phone.

A display formula that starts a list item lies on the line of the item's bullet or number, at the start edge of the item's text, open or closed. When it is wider than the room there, it takes the line below and scrolls sideways there. A line of its own below the marker was rejected for a formula that fits, because the marker would then stand alone. The layout puts the formula's text between U+2066 and U+2069, as the parser does for an inline formula.

A display formula's `\tag` sets in the paragraph's regular font at its size, in parentheses unless it comes from `\tag*`, as amsmath sets it in `\normalfont`. It sits at the right edge of the text width on the formula's baseline. A closed formula with a tag beside it stays centered, unless the room beside it is less than four times the tag's width, and then it moves left by half the tag. When the text width cannot hold the formula, the tag and a quad, the tag moves below the formula, one `\baselineskip` of 1.2 em under its baseline, or under the formula's depth, the tag's height and a `\lineskip` of 0.1 em when those pass the `\baselineskip`. amsmath 2.18f makes an equation's tag a TeX `\eqno`, which TeX places this way (read 2026-12-19). The tag belongs to the formula's piece, so it scrolls with a formula wider than the text width.

A `\tag` on a row of `align`, `gather` or another alignment of lines typesets when the alignment is the whole formula, which is where LaTeX allows it. Each tag sits at the right edge on its row's baseline. A tag without room moves below its row, by the same rule as a formula's, and pushes the later rows down. Each row of a `gather` is centered by itself and moves left for its own tag, as a formula does. The rows of an `align` move together, so its columns stay aligned. When a row would end within its tag's width of the tag, they move left until that row is in the middle between the left edge and its tag. amsmath 2.18f places them this way, but it also spreads several pairs of columns over the width of the text, which this library sets a `\minalignsep` apart (read 2026-12-22). A formula with a row's tag anywhere else, or in an alignment with an `\hline`, shows its source.

Line breaking inside a display formula, as Microsoft Office and MathJax 4 can do (2026-12-15), was rejected for now. Its breaks move the alignment of `aligned` and `cases`, and no TeX-family engine does it by default.

### Streaming and reuse

An open formula lays out whole on each append, which the length limit bounds. That is an exception that [Engineering.md](Engineering.md#performance) names to the rule that the work of an update grows with the size of the update. An append to an open formula counts as a change at the formula's start, because it can change the whole formula, as `\over` does. The engine's rule in [TextEngine.md](TextEngine.md#streaming) then lays out again from the first line whose decision depends on the formula, which can be the line before it, when a formula that shrinks now fits there. A closed formula keeps its box, so a new width only breaks lines again around it and places a `\tag` again. The module is a pure function of the math list, the font instances and the theme, like the rest of layout, and it runs in the same jobs on any thread.

## The math font

The library uses STIX Two Math 2.13 build 171 by default. It is licensed under the SIL Open Font License 1.1, and its OpenType file holds 838,652 bytes with the SHA-256 `3a5f3f26f40d5698b3c62dd085d48d6663696a3f80825aab8b553d5097518e8c`, the file of the [v2.13b171](https://github.com/stipub/stixfonts/tree/v2.13b171/fonts) tag (2026-12-15). The plain v2.13 tag holds build 170, whose file has the same length but other connector lengths in the assembly of the left brace, so the build number matters. The font covers every character of the blocks that the table below counts except nine keyboard arrows from U+21EB to U+21F3 and three symbols of Miscellaneous Mathematical Symbols A, none of which has a LaTeX name in the W3C's character table. Other letters of the Greek and Cyrillic scripts fall back as text does.

iOS and macOS ship this exact file as a system font, whose SHA-256 matches the tag's ([Apple](https://developer.apple.com/fonts/system-fonts/), read 2026-12-15). On iOS 26.5 and 27.2 simulators, an app's `CTFontCreateWithName` returned `STIXTwoMath-Regular`, and `CTFontCopyTable` returned its 27,408-byte MATH table (2026-12-15). The iOS library therefore takes the font from the system and adds no bytes to an app. The iOS tests lay formulas out with it on each new runtime. If a future iOS lacks the font or ships another build, the library bundles build 171 from then on. On an iOS without the font, formulas show their source. Android ships no math font ([fonts.xml](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/data/fonts/fonts.xml), read 2026-12-15), so the Android library bundles the same file, and every native platform lays out with the same metrics.

On iOS, the first reply with math on starts to create the font off the main thread, together with the faces of the text around its formulas. Without that, the first layout with a formula would create them, which runs on the main thread for a finished reply that opens with a formula on screen and for a display formula that begins a new block. A layout on the main thread that comes before the font is there waits for the rest of its creation. Showing the formula's source in the meantime was rejected, because the source would flash and then move the text below it. On an iPhone 17 Pro the font took 0.6 to 0.7 ms to create, and 4.6 ms in the first launch after the app was installed, as [Budgets](#budgets) records. In the demo on an iOS 27.2 simulator, a layout on the main thread took about 2 ms to create the fonts before and found them ready afterwards, both when a finished reply opened and when a reply began with a display formula (2026-12-22).

The tests and references set the text of formulas in STIX Two Text 2.13 build 171, whose Regular, Bold, Italic and Bold Italic files the Makefile downloads from the same tag at their pinned SHA-256. They are licensed under the SIL Open Font License 1.1 with the same Reserved Font Name and trademark notice as STIX Two Math (2026-12-18). The library ships none of them, because the text of a formula takes the paragraph's own fonts.

STIX Two Text covers no character that STIX Two Math lacks, so a reference of fallback needs a third font that both the browsers and the tests have. A character that neither STIX font has falls back to Noto Sans Armenian, whose Regular file of 15,208 bytes the Makefile downloads from commit `1aaeb679c5818b9de345434746aee04a84dd056b` of the Noto project's site repository at the SHA-256 `d382369b75f3dfeb375bceb403a72534d5cebc7e6b2bad45693097f0812a6e59`. It is licensed under the SIL Open Font License 1.1 without a Reserved Font Name, and its name table notes that Noto is a trademark of Google (2026-12-18). The library ships it neither, because fallback takes the platform's fonts.

The web serves the tag's own WOFF2 file of 551,908 bytes, with the SHA-256 `094191335def3f0452c81ec0713cfc2f29bb6af8cecbf79b60881fbf2db97562`, after `local("STIX Two Math Regular")` and `local("STIXTwoMath-Regular")`, the font's full and PostScript names. A browser that exposes a system copy then downloads nothing, but it may use another build than the native platforms, so exact metrics on the web hold only for the downloaded file, which the web tests use. The license reserves the name "TM Math", and its notice names "STIX Fonts" as a trademark of the IEEE (2026-12-15). The library ships the files unchanged under their own name, which neither limits.

| Font | Look | License | OpenType bytes | Coverage that the measurement found |
| --- | --- | --- | --- | --- |
| STIX Two Math 2.13 build 171 | Times | OFL, Reserved Font Name | 838,652 | Every counted character but 9 of 112 arrows and 3 of 48 symbols in Miscellaneous Mathematical Symbols A |
| New Computer Modern Math Book, from newcomputermodern 8.1.1 | Computer Modern, heavier strokes | GUST Font License | 1,432,068 | Every counted character but 62 of 64 Cyrillic letters |
| Latin Modern Math 1.959 | Computer Modern | GUST Font License | 733,736 | 79 of 112 arrows, 26 of 256 supplemental operators, none of Miscellaneous Mathematical Symbols B |
| Noto Sans Math 3.000 | Sans serif | OFL, no Reserved Font Name | 479,308 | Every counted character but 40 of 80 letterlike symbols and the Cyrillic letters |
| Fira Math 0.3.4 | Sans serif | OFL, no Reserved Font Name | 179,840 | 3 of 256 supplemental operators |

The fonts were measured with fontTools on 2026-12-15. These are the counted characters.

- The ASCII letters and digits.
- The Greek letters from U+0391 to U+03C9 and the variants U+03D1, U+03D5, U+03D6, U+03DD, U+03F0, U+03F1 and U+03F5.
- The 64 basic Cyrillic letters from U+0410 to U+044F.
- The whole blocks Letterlike Symbols, Arrows, Mathematical Operators, Miscellaneous Mathematical Symbols A and B, Supplemental Arrows A and Supplemental Mathematical Operators.
- From Miscellaneous Technical, the ceilings and floors from U+2308 to U+230B, U+2312, U+2322, U+2323, U+23B4, U+23B5 and the brackets from U+23DC to U+23E1.
- The assigned characters of Mathematical Alphanumeric Symbols.

Miscellaneous Symbols and Arrows is not counted, because none of the 190 of its 254 characters that STIX Two Math lacks has the Math property.

New Computer Modern Math is the strongest alternative. It looks like the Computer Modern of KaTeX's fonts, it is the default math font of typst and the base of MathJax 4's font (2026-12-15), it is maintained, and it has a bold math face. It would add 1.4 MB to every iOS app for each weight, and its license, the LaTeX Project Public License with a request to rename derived fonts, fits an Apache 2.0 library less simply than the OFL. Latin Modern Math has not changed since 2014 and lacks symbols that KaTeX supports. The sans serif fonts match the system text better, but readers expect the serif letters that KaTeX, MathJax and LaTeX draw, and Fira Math lacks much of the subset.

An app will be able to name any font with a MATH table, as [Turning math on and off](#turning-math-on-and-off) says. STIX Two Math has no bold face, so formulas keep their regular weight under Bold Text, an exception that [Engineering.md](Engineering.md#accessibility) names.

## Requests to the text engine

Math needs a new kind of input to the engine and new items in the display list. These are the requests, numbered so the engine's design can answer each one. [TextEngine.md](TextEngine.md#math) accepts all eleven and says how the engine meets each. Requests 5 and 6 change the display list format, and [DisplayList.md](DisplayList.md) specifies them.

1. Font instances of the math font at the sizes the math module computes, with `ssty` off in display and text styles, its first alternate in script style and its second in scriptscript style, and the font's tables, MATH included, through the font provider. On iOS the provider serves the system's build 171, and on Android the bundled file.
2. Text styles and color roles in the theme for math and for math errors, and the name of the math font.
3. Boxes that the core sizes, as a new input to the line breaker. A formula piece is a box with a width, a height and a depth that the breaker never splits, the line box grows to the tallest box on the line, and a box wider than the line takes a line of its own as a piece that scrolls.
4. The engine's own analysis switched off inside a formula's range, which holds TeX source. That covers line breaking by UAX #14, bidi classes, grapheme segmentation when a query runs, font fallback and the word tokenizer. The formula is one left-to-right isolate, which the isolate characters that its delimiters show in the rendered text open and close, as [Rendered text](#rendered-text) describes, and the math module shapes `\text` itself.
5. Formula pieces in the display list. Each line lists the pieces of formulas on it. A piece entry holds the formula's identity, the rendered range of the piece and of the whole formula, the piece's left and right edges, its height above the baseline and its depth, its first run and run count, and its first rectangle and rectangle count, so a piece that scrolls moves its rules with its glyphs. The first piece's range starts at the formula's U+2066 and the last piece's ends after its U+2069, or at the end of an open formula, so the pieces of a formula cover its whole range. An entry repeats in each line group that the piece reaches, so a piece longer than 4,096 glyphs stays whole. Each copy has the same identity, ranges and box, and counts its first run and first rectangle in its own group's arrays. DisplayList.md's rule that a line's runs are in visual order from left to right changes so that a piece's runs may overlap and come in any order, while the pieces themselves keep the visual order. Its rule for a line without glyphs changes too, because a line's ink and content edges include its pieces' boxes, so a line that holds only `\boxed{\quad}` keeps the width of the box.
6. Diagonal strokes, a line item with two end points, a thickness and a color, which an axis-aligned rectangle cannot express. A reader of version 1.0 skips a rectangle of a kind it does not know but rejects a line group with an array it does not know, so version 1.0 of the format holds this item along with the pieces of request 5, and only drawing strokes waits for the second tier.
7. Selection and geometry that treat a formula as one unit through its piece entries. The caret stops only at a formula's outer edges, a hit on any piece widens to the whole formula, and the scroll offset and clipping of a scrolled piece enter hit testing. `text(in:)` and the tokenizer follow [Selection and copy](#selection-and-copy), and `MarkdownDocument` gains two queries beside `text(in:)`. One returns a range's text as a copy gives it, which a host calls for a copy across documents. The other widens a range to whole formulas, so a host's own caret movement and selection never stop inside one.
8. Views that scroll sideways for a display formula or a piece wider than the text width, which the platform mounts, reuses and removes like a code card's view, clips to the text width, and converts between its own coordinates and the paragraph's.
9. An append to an open formula treated as a change at the formula's start, so layout starts again from the first line whose decision depends on the formula, as an exception to the rule that the work of an update grows with its size.
10. A cache of the boxes of closed formulas, keyed as [Formula identity](#formula-identity) describes, counted in the engine's memory budget.
11. A layout input that leaves a waiting record out. It gives the offset of the record's start in the rendered text, and the paragraph lays out only up to it. Setting or clearing it gives the paragraph a new input version without an append, so layout, geometry and accessibility change in one commit when the platform's cap expires.

## Drawing

iOS draws a formula with no path of its own. Its glyphs come from the shared atlas, which Core Text rasterizes from the system's STIX Two Math, and its rules are drawn like the rectangles of other text, as [TextEngine.md](TextEngine.md#drawing-on-ios) describes. Core Graphics moves each glyph down to a whole pixel and draws a rule at its exact place, so iOS moves the bar of a radical down as far as its sign. Android draws the same display list once its renderer exists, with the bundled font.

Some formulas show their source on iOS until their part of the reply can typeset them. They are every formula of a block or a table cell that TextKit 2 lays out, such as a paragraph with an HTML tag. A display formula with a `\tag` that starts a list item shows its source too, because a tag needs the edge of a line that the formula has to itself. A display formula starts a list item 9 times among 12,392, in 3 of the 31,482 replies (2026-12-22). A formula that passes a limit of the core shows its source too, in the font of code.

The web keeps its text in the DOM, so it draws no display list. The math crate, compiled to WebAssembly with the core, writes MathML Core for each formula, with `display="block"` for display math and the TeX source in an `annotation` with the encoding `application/x-tex`, as KaTeX writes it (KaTeX 0.19.1, 2026-12-15). Chrome, Edge, Firefox and Safari render MathML Core (2026-12-15).

The MathML follows TeX where the two differ. Each `mo` carries its `form` and the `lspace` and `rspace` that TeX's table gives it, and an element deeper than scriptscript carries `scriptlevel="2"`, so the browser stops shrinking where TeX does. MathML Core has no `menclose`, `mlabeledtr`, `columnalign` or `rowlines` (2026-12-15), so the writer uses the CSS that Core allows on its elements.

- `\boxed` is an `mrow` with a border and padding.
- `\hline`, `\hdashline` and the rules of an `array` are solid or dashed borders of its `mtd` cells, and a column's alignment is the `text-align` of its cells. Two rules side by side are a double border as wide as LaTeX's pair, which is solid even when the rules are dashed, because CSS has no dashed double border. A vertical rule is a border of the cell before it, or of the first cell for a rule before the first column, so a row without that cell has no such rule, as in LaTeX. A matrix with a horizontal rule keeps the `\arraycolsep` in its outer cells and takes it back with negative margins, so the border reaches past the table's box as the rule does in LaTeX. In a script, the margins sit on an `mrow` at the text size around the `mtable`, so they match the padding of the cells, and a row's tag takes its space from the right padding instead of a margin.
- Each row of an alignment other than `smallmatrix` and `subarray` starts with an `mspace` as tall and as deep as LaTeX's strut, 0.84 em above the baseline and 0.36 em below it, so a row is at least that tall. The strut of `cases` is 1.2 times that, 1.008 em above and 0.432 em below, because amsmath sets its `\arraystretch` to 1.2, and so is the strut of an array or a matrix anywhere inside `cases`. amsmath's alignments of lines and mathtools' cases add `\jot`, 0.3 em, of padding under each row but the last and a row above a horizontal rule. A positive length after the `\\` of an array, of `cases` or of a matrix other than `smallmatrix` is padding under the row's strut, and any other length is added to the padding under the row's cells and its tag. The `mtable` has a `line-height` of 0, because Firefox gives each cell a line box as tall as the line height of the cell's font, which made a row taller than its strut and its cells and put the rows of `smallmatrix` 1.4 em apart (Firefox 162, 2026-12-17).
- The cells of an alignment in a script carry `scriptlevel="0"`, because TeX sets each cell at the text size, while the `mtable` stays centered on the axis of the script.
- `smallmatrix` sets its cells in an `mstyle` of script level 1 and has a thin space on each side, as amsmath does. Its rows have no strut, and each row right below another row starts with an `mspace` 0.45 em tall instead, which with a row gap of 0.15 em keeps its baselines at least 0.6 em apart, as amsmath's 6 points are at a 10 point size.
- `subarray` and `\substack` set their one column in an `mstyle` of script level 1 with no space beside it. Each row right below another row starts with an `mspace` 0.4935 em tall, which with a row gap of 0.105 em keeps the baselines at least 0.5985 em apart, the distance that amsmath takes from STIX Two Math.
- `\overline` and `\underline` are borders over and under their base, with the overbar and underbar gap and thickness of the font.
- A fraction has TeX's null delimiter space of 0.12 em as padding on each side that has no delimiter.
- The labels of an extensible arrow such as `\xrightarrow` have padding of 5.5 mu at the arrow's tail and 8.5 mu at its head, which makes the arrow as wide as amsmath makes it and puts each label where amsmath's kern puts it. Each label of `\xrightleftharpoons` has the padding of the harpoon next to it, as in mathtools 1.32, and those of `\xlongequal`, which has no head, have the 9 mu on each side that extarrows 1.2.0 gives them (read 2026-12-22).

A display with a tag is an `mtable` as wide as the display, with an empty cell of half its width before each row and the tag in a cell of half its width after it, as Temml writes it ([`buildMathML.js`](https://github.com/ronkok/Temml/blob/abf3a71247c3b7a7469f533da7025c5dfa6b7056/src/buildMathML.js), read 2026-12-17). WebKit lays out no CSS grid or flex on MathML, and Chrome stretches the table only when the `math` element is a CSS block (Chrome 159 and WebKit 22625, 2026-12-17). Inside a flex or grid item WebKit keeps the table narrow, so there the tag sits right after the formula. Temml draws `\overline` as a border in Chrome and WebKit too, because WebKit leaves a gap between a stretched `mo` and its base. A prime stays on the baseline after its base, because Unicode's prime characters already sit high, and a wide accent such as `\widehat` is the combining mark that math fonts give wider variants.

MathML Core never breaks a line of math ([MathML Core](https://w3c.github.io/mathml-core/), read 2026-12-15), so the web splits an inline formula into one `math` element for each piece, as MathJax 4 does (2026-12-15). A `wbr` between pieces marks each break opportunity, the explicit `form` keeps an operator at the edge of a piece infix, and one left-to-right isolate holds all the pieces. The pieces are hidden from assistive technology. One complete `math` element for the formula, which only assistive technology reads, stands beside them, outside the selection, so a copy never holds the formula twice. A display formula sits in a container that scrolls sideways. The web tests copy across formulas and the text around them in Chrome, Firefox and Safari.

## Selection and copy

A formula is one unit for selection. The caret stops at its outer edges, which are before its U+2066 and after its U+2069, or at the end of an open formula, and at the start and end of a display formula's block. No position falls inside a formula, and a selection that touches part of a formula covers all of it, as KaTeX's copy-tex extension widens a selection (KaTeX 0.19.1, 2026-12-15).

Copying gives each formula as its TeX source with the delimiters the reply used, such as `$x^2$` or `\(x^2\)`, so a paste into a Markdown editor or a chat keeps the math. Copy maps the rendered text back to the source through the segments. Each segment of an inline formula copies as the source it covers, so U+2066 and U+2069 copy as the delimiters they stand for, except that the `\|` segment of a table cell copies as the `|` it shows. A formula that is still open copies its whole source range, including what the core holds back, and so has no closing delimiter. A waiting record that shows copies the source that its segments show. A display formula copies its delimiters from its record and keeps its lines, without the markers of its containers, and a fenced formula copies as a fence with the info string `math`, made of more backticks than any run of backticks in its content. A selection of one formula alone copies with its delimiters too, as copy-tex does. Copying MathML as rich text is left out of this design.

`text(in:)`, which Look Up, Translate and Share read, returns the rendered text, so its offsets agree with every other `UITextInput` position. For an inline formula that is its TeX content between the two isolate characters. A host that embeds documents copies through the query that request 7 adds. The tokenizer that a double tap uses treats a formula as one word. A copy gives a formula's source with its delimiters, so a formula is the one thing whose copy differs from the text the reader sees, as [Engineering.md](Engineering.md#accessibility) says.

On the web, the browser would copy the characters of the MathML, so Firefox pastes (x+y)/2 as "x+y2" ([bug 1277701](https://bugzilla.mozilla.org/show_bug.cgi?id=1277701), open on 2026-12-15). The web build handles the copy event and writes the same text as the native platforms.

## Accessibility

On iOS, each formula is an accessibility element of its own, in reading order, and a paragraph that holds inline formulas splits into elements for its runs of text and its formulas. A run of only spaces, bullets and the punctuation of a sentence, such as the period after a formula, gets no element, because VoiceOver would stop there and say nothing of use. A heading with formulas stays one element, also inside a quote or a list item, so the rotor finds it once, and it reads its formulas in words. So does the element of a link whose text holds a formula, and that of a table cell, which stays one element so that VoiceOver can name its row and column. A formula's element always takes its label from the math crate's spoken form, which `FormulaAccessibility.label(in:)` turns into words. The element returns no `AXMathExpression` until a check shows that VoiceOver uses one, because the check below found that VoiceOver ignores it.

The words are in the language of the reply, not of the device, because VoiceOver reads the sentence around a formula in the reply's language. `FormulaAccessibility.Language(of:)` takes it from the text of the paragraph, quote or list item that holds the formula, without the formulas in it, so TeX does not count as English. A formula with no words around it, and any formula in a table, takes the nearest text above it, or the first text of the reply when it has none above. Text in a table counts only in a reply without other text, and then the first rows count together, because the words of a cell are often too few to tell a language. The framework takes "Энергия" alone for Kazakh and "Сила" for Bulgarian (macOS 27.0.1, 2026-12-23). The element sets `accessibilityLanguage` to the language of its words, so VoiceOver speaks them with a voice for that language. The Swift package has words for English and Russian. A paragraph in any other language, or in one that the NaturalLanguage framework cannot tell, gives English.

English reads each token in MathSpeak's words, as Speech Rule Engine 4.1.6 speaks them, such as "start fraction a over b end fraction". A binomial reads "start binomial" and "end binomial" in place of its "StartBinomialOrMatrix" and "EndBinomialOrMatrix", because its token already tells it from a matrix. Russian takes its words from the Russian rules of [MathCAT](https://github.com/NSoiffer/MathCAT) 0.7.7, such as "дробь числитель а знаменатель бэ конец дроби". A Russian accent follows its base, as in "икс крышка", an accent below adds "снизу", and "количество" comes first when the base holds more than one token. A Russian root with an index reads "корень степени 3 из икс", and a root without one reads "квадратный корень из икс". Russian reads each `Baseline` as "конец индекса", which ends the scripts before it. A superscript right after a subscript can belong to the same base or sit inside the subscript, and only a later `Baseline` tells which, so the end does not name the script. A Russian layout such as `aligned` or `cases` starts with "таблица" and ends with "конец таблицы", so a listener can tell what follows its last row. Every character that `symbols.txt` names has a name in both languages. A table of names finds a character by its Unicode scalar, so the ohm sign reads "ohm" and not as the letter omega that it is canonically equivalent to. A letter or digit of a mathematical alphabet, such as `𝐯`, `ℝ` or the `𝟙` of `\mathbb{1}`, joins the words for its style to the name of its plain character, as in "double struck upper R". Math letters are italic already, so a letter says "italic" only in English and only beside another style, as in "bold italic a". A combining mark without a name stays on the word before it.

Of the 4,255 replies with math in the [measurement of 2026-12-20](#how-the-replies-were-measured), 67 are in a language other than English, and 66 of those are WildChat's, 61% of its 108 replies with math. Russian has 31 of them, Indonesian 9, Spanish 5, French and German 4 each, Chinese and Persian 3 each, Italian 2, and other languages 6. MathCAT 0.7.7 has rules for the languages of 60 of the 67, and Speech Rule Engine 4.1.6 has MathSpeak for Spanish, French, German and Italian (2026-12-20).

The Swift package can still build an `AXMathExpression`, which the Accessibility framework offers from iOS 18.2 on (iPhoneOS 27.3 SDK, read 2026-12-15). Its classes follow MathML, so most of the math list maps onto them directly.

| Math list | `AXMathExpression` |
| --- | --- |
| An ord atom of a letter, a number or an operator | `AXMathExpressionIdentifier`, `AXMathExpressionNumber`, `AXMathExpressionOperator` |
| Text from `\text` | `AXMathExpressionText` |
| A list or a group | `AXMathExpressionRow` |
| A fraction | `AXMathExpressionFraction` |
| A binomial, which has no bar | `AXMathExpressionFenced` with parentheses around an `AXMathExpressionTable` of one column and two rows |
| A square root | `AXMathExpressionRoot` with the index `2`, because its initializer requires an index |
| A root with an index | `AXMathExpressionRoot` |
| Scripts | `AXMathExpressionSubSuperscript`, with an empty `AXMathExpressionRow` for a missing script |
| Limits on a big operator | `AXMathExpressionUnderOver`, with an empty row for a missing limit, because its initializer requires both |
| `\left` and `\right` | `AXMathExpressionFenced` |
| An alignment or a matrix | `AXMathExpressionTable`, with its rows and cells |
| An argument that has not arrived | An empty `AXMathExpressionRow` |
| An error | `AXMathExpressionText` with the source of the failed token |
| A formula that its display list lays out as its source | An `AXMathExpressionRow` of one `AXMathExpressionText` with that source |

The core lends the tree and the spoken form through `rmd_formula_accessibility_create`, as arrays of nodes in preorder and of tokens, and the Swift package builds the `AXMathExpression` from them. A formula that its display list lays out as its source reads as that source even when the math crate could read a tree from it, so VoiceOver speaks what the reader sees.

On iOS 27.2, the `expressions` getters of `AXMathExpressionRow` and `AXMathExpressionTable` return an empty array, so the Swift tests check the package's own tree instead (2026-12-20).

VoiceOver moves through the structure of MathML on the web ([Apple](https://support.apple.com/guide/iphone/use-voiceover-in-apps-iphe4ee74be8/ios), read 2026-12-15). A check on an iPhone 17 Pro with iOS 27.0.1 tested whether it does the same for an element of a custom view (2026-12-20). Seven formulas, from a square root and a binomial to a matrix, each sat on an element that adopts `AXMathExpressionProvider`. Each formula came in four forms. One had only an expression, one only the spoken form as its label, and one had both. The fourth had only an expression whose rows were `AXMathExpressionFenced` with empty delimiters, which keeps the empty getters out of the way. VoiceOver focus moved by a layout notification, and the speech was read from VoiceOver's caption panel.

VoiceOver spoke the label word for word, such as "start binomial n choose k end binomial", also on an element that had an expression, and never said "math" first. It said nothing for an element that had only an expression, in either shape. So the label carries every formula. The check did not try the full-screen view of a formula, the rotor or flick navigation, so they may still use an expression.

The rest of the check ran on the same phone with elements that carry only the label (2026-12-20). Focus again moved by notification in place of swipes, and the speech was read from a screen recording of the caption panel. In a sentence, VoiceOver read each run of text and each formula as a stop of its own, in order, such as "The roots", "x subscript 1 baseline" and "and". A formula wrapped across two lines, as one element whose path covers both pieces, read once and whole. Next to Russian text, the formulas read with the same words whether their element named Russian or no language. A formula that VoiceOver had focused read its first label and nothing after it. Changing the label in place, posting a layout notification and replacing the element brought no new speech, even with focus moved to the new element. In a web view, VoiceOver read the MathML of a square root as "square root of x + 1, end of root, Math" and offered the full-screen view, in its own words rather than the spoken form's.

A third check ran on the same phone with the words of `label(in:)` (2026-12-20). The speech was read from screen recordings of the caption panel without sound, and the voice was not heard. Next to Russian text, VoiceOver read the Russian words of each formula in full, such as "корень степени 3 из 8 конец корня равно 2", whether the formula's element set `accessibilityLanguage` to "ru" or to no language. Next to English text, it read the English words. Which voice speaks an element is documented platform behavior. `UIAccessibility.h` in the iOS 27.3 SDK says that `accessibilityLanguage` "Returns the language code that the element's label, value and hint should be spoken in. If no language is set, the user's language is used." (read 2026-12-20).

A formula that streams while VoiceOver focuses it posts no announcement, because an announcement interrupts other speech and a formula stays open for seconds. It keeps its first label until focus comes back to it. The check did not try the `updatesFrequently` trait. Braille was not checked, and it does not hold up Step 4.

On Android, TalkBack reads a content description that the platform assembles from the math crate's spoken form. The crate emits it as tokens, such as the start of a fraction, "over" and a superscript, and the Android library turns them into words from its string resources, so another language needs no change to the core. It takes the same words and the same language rule as iOS, and it waits until an app turns math on in Android.

The tokens follow MathSpeak as [Speech Rule Engine](https://github.com/Speech-Rule-Engine/speech-rule-engine) 4.1.6 speaks it (run 2026-12-18). A matrix, an array and cases read cell by cell, so the value and the condition of a case stay apart, unless every row of the cases holds one cell. Speech Rule Engine reads the cells of `aligned` too, but the spoken form reads each of its lines whole, because its `&` only lines up the relations. The character runs of one `\text` argument that follow one another are one token even where their style changes, so `\text{not\textbf{able}}` reads as "notable", while a formula or an undefined command inside the argument splits it.

On the web, screen readers read the MathML. VoiceOver with Safari reads it, NVDA has built in MathCAT since 2026.1, and JAWS reads it through MathCAT in English and Spanish (2026-12-15).

Formulas scale with their text at every Dynamic Type size. Their colors are color roles, so dark mode and Increase Contrast apply. Nothing in a formula animates, and Smart Invert treats it as text.

## Budgets

These budgets were set before anything was measured, as [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) sets the engine's. They apply on an iPhone 17 Pro in Release. The benchmark app measures the rows that need no drawing, as [Testing.md](Testing.md#benchmarks) describes. The measured replies are not committed, so it times the formulas of the two committed corpora and formulas joined from them at the measured lengths, after one warm-up pass unless a row says cold, and reports the median and the 99th percentile. The last column gives the range over three launches of the app on an iPhone 17 Pro with iOS 27.0.1, on 2026-12-19 for the appends and on 2026-12-20 for the formulas.

| Budget | Bar | iPhone 17 Pro |
| --- | --- | --- |
| The core's appends with math on | Within the budgets of [Engineering.md](Engineering.md#performance) on `mixed`, `steps` and the `math` document in `fixtures/documents` | Within them. The slowest document, `mixed`, took at most 1.3 µs at the median, 3.8 µs at the 99th percentile and 5.3 ms in one append. |
| Parsing and laying out one inline formula | At most 30 µs at the median and 150 µs at the 99th percentile | 11 to 15 µs and 50 to 59 µs over 368 formulas. Formulas of 152 code units took 91 to 103 µs at the median. |
| Parsing and laying out one display formula | At most 150 µs at the median and 1 ms at the 99th percentile | 12 to 14 µs and 32 to 47 µs over 60 formulas. Formulas of 314 code units took 87 to 113 µs at the median, and formulas of 1,520 took 370 to 508 µs. |
| The first formula of a reply, cold, with its font instances created | At most 2 ms | 7.0 ms in the first launch after installing the app, over the bar. 1.0 and 0.95 ms in the two launches after it. |
| One append to an open formula of 8,192 code units | At most 4 ms | 1.7 to 2.0 ms at the median, of which the append takes under 1.2 µs. The slowest of 20 layouts took 2.7 to 3.6 ms. |
| All math work over one streamed reply with 150 formulas | At most 5% more CPU time than the same reply with math off | 3% more, 872 ms with math and 846 ms without at the median of five launches each |
| Layout and drawing of a paragraph with 50 inline formulas and of an alignment at the length limit | No main-thread stall longer than one frame at 120 Hz | Missed. The longest turn of the main thread took 9.7 ms at the median of three launches, and 8.2 ms with math off. With Metal instead of tiles it took 4.7 ms at the median of ten launches, from 2.1 to 9.1 ms |
| Scrolling the `math` document with a selection across formulas | No more hitch time, as [Testing.md](Testing.md#benchmarks) measures it, than the same document with math off on the same run | No hitch in three launches with math on and in three with math off |
| Memory that math adds while the `math` document is on screen, the box cache included | At most 2 MB at its peak | Missed. 2.3 MB right after the document opens, and 1.8 MB after a scroll through it |
| Memory that math adds while a chat of eight replies with 150 formulas each is on screen, the box cache included | At most 4 MB at its peak | 1.8 MB after a scroll through the chat |
| Binary size of the math crate and the layout module in a stripped arm64 app | At most 250 KB | 203,413 bytes |
| Font bytes that an app carries | None on iOS, 838,652 on Android, and 551,908 on the web, downloaded only by a page with math and not by a browser that exposes a system copy | None, because iOS ships the font |

The rows for replies on screen come from the scenarios `stream-math`, `stream-math-limits`, `scroll-math` and `scroll-math-chat` of the benchmark app, each with math on and with math off, on 2026-12-23. The memory is the heap when a run ends and not its peak, because the footprint, whose peak the kernel reports, also counts the pixels of the tiles. A reply frees its parser and its parsed blocks once it ends, because the layout has its own copy of what it shows. While replies kept them, math added 4.9 MB to the document and 2.6 MB to the chat.

The paragraph with 50 formulas misses its bar because each update of a paragraph draws all of its visible tiles again on the main thread, and most of that time goes into the text around the formulas. Metal draws off the main thread. Neither the ten launches with it nor the runs with tiles dropped a frame.

A chat of 30 replies, each with six wide formulas and a wide table, was scrolled, flung and dragged sideways on an iPhone 17 Pro with iOS 27.0.1 on 2026-12-22. It dropped no frame at 120 Hz, neither with tiles nor with Metal. The longest turn of the main thread took 7.3 ms with tiles and 7.7 ms with Metal in a fling. The same fling through a chat without formulas took 6.4 and 5.5 ms.

The iPhone missed the cold bar, which stays as written. The measurement created the font where the first formula laid out. The library has since moved that work off the main thread, as [The math font](#the-math-font) describes, but the first layout alone took 2.4 ms in the first launch, so a formula can still miss the bar there.

Long inline formulas missed the bar at first. The corpora's inline formulas are 22 code units long at the median, longer than the measured replies' 10 and 12. Twenty formulas of 152 code units, the 99th percentile of Gemini's inline formulas, each a list of corpus formulas joined by commas, took 168 to 207 µs at the median on 2026-12-19, about 1.3 µs more for each code unit above 22. A profile of the same formulas in a release build on a Mac put 31% of their time in compiling HarfRust's shape plans and 26% in measuring the extents of glyphs from their outlines. The math typesetter shapes each distinct symbol of a formula in a call of its own, and HarfRust compiled a plan for every call. STIX Two Math keeps its outlines in a `CFF` table, and every layout measured its glyphs again, for the formula's boxes and for the ink of the line. Each font now keeps the plans compiled for its face and the extents of each glyph that it measured, which brought the formulas to 91 to 103 µs and the slowest layout of the open formula from 4.1 to 4.7 ms down to 2.7 to 3.6 ms. Text analysis now takes about a quarter of the time on the Mac, half of it for the paragraph and half for the grapheme boundaries of the formula's source, where a line may break. Each time includes the 2.2 to 2.7 µs that a paragraph of one letter takes without a formula.

The cold bar fails on the first formula after the app is installed. Of its 7.0 ms, creating STIX Two Math by name and sizing it to the system font's x-height took 4.6 ms, adding the font to the core took under 0.1 ms, and the first layout took 2.4 ms. In the next two launches the same steps took 0.6 to 0.7 ms, under 0.1 ms and 0.25 to 0.34 ms. Most of the first launch's time is work done once, most likely the first read of the font file and of the app's code from storage, which the later launches found in memory. This run cannot tell whether a reader's first formula after the phone restarts pays the same cost. A fresh font state in a process that had already created the font took 99 to 122 µs for its first formula. The measurement starts from a state that has laid out text in the system fonts, so it leaves out the work of the text itself.

The binary size comes from the link map of the benchmark app's Release build for devices, as [Testing.md](Testing.md#binary-size) describes. The math crate, the layout's `math` module, the C ABI's formula code, code generated for their types, and the constants and unwind entries that only they use take 203,413 bytes.

## Tests

The parser's tests read a file of math examples in the format of the CommonMark spec, which covers these cases.

- Each delimiter, and runs of dollars.
- Display delimiters in the middle of a line, after four spaces of indentation, and with text after the closing delimiter.
- Prices before and after their amount, currency codes, and a closing `$` whose period and digit arrive in separate appends.
- Shell variables and shell parameters.
- Prices and formulas in one sentence.
- Formulas in containers and table cells.
- Precedence against code spans, emphasis and links.

Every example also streams in every split into appends and must give the model of one push, and the tests check the identity of each formula, its rendered text and the waiting flag after each append. A platform test streams a paused `$5`, lets its cap expire on the injected clock, and resumes it once into a price and once into a formula, checking layout, geometry and accessibility after each step. The patch fixtures gain cases for the new flags and values, and the fuzzer generates math, as [Parser and patch format](#parser-and-patch-format) describes. The measured replies are not committed, because not every source states a license, but the examples hold one of each case they showed.

A corpus of formulas written for the repository uses every command of each tier, the letters that map to Letterlike Symbols, and letters that the math font lacks. For each formula, every prefix must parse and lay out without a panic, and the layout of the whole formula while open must equal its layout once closed when nothing was missing, apart from a trailing bin atom and the position of an open display. A generator of TeX tokens fuzzes the math crate and the layout module at each limit and one past it, and checks that a formula past a limit shows as its source and stays so. A shorter prefix can go past a limit that a longer one stays within, because a later character can change what an earlier one means, as `\e` in a subscript is a command and `\end` is not, so the core keeps the formula as its source rather than relying on the crate to stay past the limit. `make fuzz-math` holds the crate's half and runs every night.

Golden tests check layout in two ways.

The Rust tests lay out a list of formulas with STIX Two Math build 171 and their text with STIX Two Text from the same build at nine tenths of the formulas' size, close to the share that the system font's x-height gives on iOS. `make` downloads the fonts at their pinned SHA-256, and the tests compare each formula with WebKit's rendering of the math crate's MathML in the same fonts. The page sets the text of each `mtext` in a span at nine tenths of the size of the `mtext`, so the text scales down in a script as the math font does. A character that neither STIX font has falls back to Noto Sans Armenian in the tests and on the page alike. They compare these measurements, each within 0.002 em.

- The width of each formula.
- The size of every glyph.
- The horizontal step from each glyph's origin to the next one's.
- The top and bottom of each token's ink, where a token is the MathML element that holds a glyph's character.
- The edges of each rule that the page can work out.

Each difference beyond that is listed in the test with its size and its reason, so a reviewer reads every new one. The reasons are the rows of the table in [Layout](#layout) that the browser decides and these thirteen others.

- Script styles take the font's `ssty` alternates, which WebKit does not apply.
- A character with an accent over it takes the font's `dtls` form, such as `i` without its dot, which WebKit does not apply.
- An accent that does not stretch over a base taller than the font's `FlattenedAccentBaseHeight` takes its `flac` form, which WebKit does not apply.
- The module shapes an operator name with the `math` script, without WebKit's Latin kerning.
- The MathML writes `\,` in an operator name as the thin space character U+2009, which STIX Two Math draws 0.042 em narrower than TeX's thin space.
- The border that draws an overline in the MathML leaves the font's `OverbarExtraAscender` out of the overline's height.
- WebKit fits the box of a combining mark, which has no advance, to its ink, so the page measures the left of the ink as the mark's origin.
- A CSS double border draws each of its lines a third of its width, so each of two rules comes out 0.08 em thick rather than LaTeX's 0.04 em.
- A cell's top or bottom border runs under the whole of its side border, where LaTeX ends an `\hline` at the middle of the outer vertical rules.
- CSS has no `\lineskiplimit`. The padding under each row of amsmath's alignments and mathtools' cases matches their `\baselineskip` for rows no taller than the strut, but puts taller rows 0.1 em closer than amsmath's `\lineskip`, and a row of `smallmatrix` or `subarray` sits farther below a row with a descender than amsmath puts it.
- The MathML writes a space at either end of a text as U+00A0, because CSS drops a space there, and STIX Two Text kerns `f` before a space and not before U+00A0.
- WebKit sets the text of an `mtext` in scriptscript style at 0.71 of its size in script style, where the math font's script sizes and Chromium give 55/70 of it (WebKit build 2405, 2026-12-18).
- CSS padding cannot be negative, so a negative length after `\\` takes off no more than the padding under its row, which in an array is none. A negative margin on the content of the row's cells does not help, because WebKit and Chromium still end each cell no higher than its baseline (WebKit build 2405 and the Chromium headless shell build 1259, 2026-12-17).

A rule has no element of its own, so the page works out its edges from the element that draws it, such as the border of an overline, the axis and thickness of a fraction's bar, or the borders of a table's cells and of a frame, and it splits a double border into its two lines. A browser dashes a border in its own pattern, so the test joins each run of the layout's dashes, from half a dash through the whole dashes to half a dash on one line, into one rule before it compares the edges. WebKit measures a character that a glyph assembly draws as one glyph, so the test joins the parts of an assembly into one glyph whose ink spans them. The test leaves out the glyph of a radical sign, because TeX and MathML Core size and place it by different rules, which the rule over the radicand shows.

The iOS pixel tests draw the corpus through the renderer that ships math and compare with references named by simulator and runtime, as [Testing.md](Testing.md#test-categories) requires. They hold the only image references.

`make math-references` measures the same page in three builds of Playwright 1.66.0, which are WebKit build 2405 with WebKit 627.1.10, Firefox build 1586 with Firefox 162 and the Chromium headless shell build 1259 with Chrome 160 (2026-12-17). The test holds the layout to WebKit and prints what Gecko and Chromium measure beside each difference that is not listed yet, so a difference where Gecko draws a glyph apart from WebKit gets a look before it is listed. TeX's rule decides either way. Firefox started from a terminal on macOS 27 cannot open its folder in Application Support and exits with "Could not find profile folder" ([bug 2078511](https://bugzilla.mozilla.org/show_bug.cgi?id=2078511), open on 2026-12-17), so the target gives it folders of its own through `MOZ_APP_DATA` and `MOZ_LOCAL_APP_DATA`.

The engines box a token differently. WebKit fits the box to the ink, Gecko stretches it over the font's ascent and descent, and Chromium's box of 𝑓 ends on the baseline though the glyph descends below it, so the test leaves Chromium's vertical positions out. Chromium also draws an operator's `lspace` outside its box, which the page allows for. Beyond the boxes, the engines part in these ways (2026-12-17).

- The layout and Gecko shape scripts with the font's `ssty` alternates and WebKit does not, so WebKit's scripts are narrower. Gecko leaves out the alternate of `=` and every alternate under `\scriptstyle` and `\scriptscriptstyle`.
- Gecko adds a sixth of an em before a fraction, even at the start of a formula, and after an upright letter or an operator name, beyond the spacing that the MathML gives.
- Gecko adds after 𝑉 about the italic correction that TeX adds, but none after 𝑓, and moves 𝐴 right by 0.062 em.
- Gecko agrees with WebKit on most rules where TeX and MathML Core part, such as the baseline drops of scripts and the operator axis. It follows TeX where WebKit does not in the gap above the limit under `\lim` in display style, the height of the label over `\xrightarrow`, and the size of the delimiters around an inline fraction or `\binom`.
- Chromium draws `\sqrt{a}` 0.418 em wider than WebKit and Gecko do, and puts 0.276 em more before the a of `\left( a \right)`.
- Chromium puts the content of a centered table cell at the cell's left edge, so the shorter rows of `matrix`, `smallmatrix` and `\substack` do not center (2026-12-20).
- Gecko and Chromium give a combining mark, such as the slash of `\not V`, the left of its whole cluster, so the page cannot place the mark in them.

The geometry tests cover these cases.

- Adjacent formulas and empty formulas.
- Wrapped formulas and a piece longer than one line group.
- Formulas in right-to-left paragraphs.
- Content made only of rules.
- Pieces in scrolled views.

The accessibility tests compare each formula's label with its expected words in English and Russian, and the copy tests compare the text of selections across formulas and across documents in a host. The demo app's `math` scenario streams a reply with formulas in a list and a quote, and with prices and shell variables in its prose. The benchmark gains a `stream-math` scenario for the [budgets](#budgets) that need a reply on screen.

## Steps

Math arrives in six steps. Each is one or more pull requests, each can be verified on its own, and each leaves the library releasable. Steps 1 to 3 change nothing that an app's readers see.

1. Parser and patch format, after #82 merges. The core recognizes math as this design describes, with the delimiter set in Rust and the C ABI and as SPI in Swift, while the platform views keep math off.
2. Math lists. The new crate turns TeX into math lists, MathML, the accessibility tree and the spoken form, within its limits.
3. Layout. The layout crate typesets math lists, once the engine's layout step brings the font provider, the shaper, the display list and requests 1 to 6 and 9 to 11. Its last pull requests lay out display formulas, then bring formulas through the C ABI with the shared font state and the box cache, and then place the tags of a display formula.
4. iOS, together with the engine's interaction step, its step 5, because formulas need the selection, hit testing and accessibility that step brings. Formulas typeset, select, copy and read aloud in every reply that the core lays out, in tiles and with Metal, and math is on by default there. The core's appends with math on kept the parser budgets on an iPhone 17 Pro, as [Budgets](#budgets) records. The Swift options are public from the pull request that turns math on. Math stays off under TextKit until the engine's step 6 deletes TextKit. Formulas in table cells and the budgets that need a reply on screen follow.
5. The web, once the web build exists.
6. Android, once its renderer exists.

## Alternatives

Rendering each formula with KaTeX or MathJax in a web view would give their exact output, but each web view costs memory and lays out asynchronously, so a reply's height would change after it appears. Its text would sit outside the renderer's selection and VoiceOver order.

iosMath and its SwiftMath port typeset TeX natively on iOS from MATH data that they convert to property lists ([iosMath](https://github.com/kostub/iosMath), 2.5.0, and [SwiftMath](https://github.com/mgriebling/SwiftMath), 1.8.0, read 2026-12-15). They run only on Apple platforms, have no rules for a formula that is still streaming, and SwiftMath wraps between any two atoms.

typst's math layout reads the MATH table and breaks inline math where TeX does, but it lives in typst-layout, whose 28 dependencies include typst's whole library, rustybuzz and ttf-parser (typst-layout 0.15.1, read 2026-12-15). That would bring a second shaper and a second font parser next to HarfRust and read-fonts, and typst's math syntax is not TeX.

Drawing formulas into images would lose sharp text at every size, selection, VoiceOver's navigation and the colors of dark mode.

All of the math code is written for this repository, as [CleanRoom.md](CleanRoom.md) requires. Its sources are The TeXbook, plain.tex and LaTeX's font definitions for the atom classes, the OpenType specification, MathML Core and Unicode's math data, and other renderers are studied only for their behavior.
