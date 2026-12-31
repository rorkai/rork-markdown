# Writing

Everything in this repository is read by someone who has none of the author's context. That covers doc comments, documents, commit messages, pull request descriptions, review replies, issues and the messages the library prints or throws. The reader is a careful engineer who decides from the first screen whether to read on, so write for one pass.

## Write for the reader

Most text that is hard to read is accurate. It is written from inside the work, so it uses words only the author knows and packs several facts into one sentence. These rules follow GOV.UK's [writing guidelines](https://guidance.publishing.service.gov.uk/writing-to-gov-uk-standards/writing-guidelines/), Google's [developer documentation style guide](https://developers.google.com/style) and the US government's [plain language guides](https://digital.gov/guides/plain-language/) (2026-12-09).

- Before you write, name who reads the text and what they decide or do with it, and keep only what serves that. A reviewer decides whether to merge a pull request, and the reader of a bug report decides whether it affects them.
- Use words that reader already knows. Say what happens, with a verb, instead of compressing it into a stack of nouns. Explain a term the reader may not know where it first appears, or write around it.
- Put more than three items in a bulleted list, one full thought per line. A run of short, familiar names, such as the iOS versions CI tests, can stay in the sentence. A list too long to read in one pass belongs in an issue, and the text links to it.
- Notes in a pull request holds the known limits of the change and its follow-ups, not every gap a review found. A gap in one of the checks goes in the [issue that tracks them](https://github.com/rorkai/rork-markdown/issues/2).
- Reread the text as someone outside the work, and rewrite any sentence that needs a second reading.

Take a pull request that adds tables. A draft of it ends with this Notes section.

> VoiceOver row order comes with the accessibility pass. Tables still misjudge merged cells, right-to-left column order, emoji widths in headers, soft hyphens, nested lists in cells, wide code spans, delimiter rows without pipes, empty trailing columns, the largest text sizes and selection across cells.

A reviewer who has to decide whether to merge cannot tell which of these gaps matter, or what "delimiter rows without pipes" means. The rewrite keeps the two facts that reviewer needs and moves each gap, with an example, into an issue.

> VoiceOver reads the cells of a row out of order until the accessibility pass lands. Tables also have known gaps, which an issue lists with an example of each.

## Sentences

Write plain, complete sentences, the way a careful engineer explains something to a colleague. Give each sentence one subject and one idea. Put a condition first, as in "If the document is empty, the view shows nothing", instead of folding it into the subject. Use the words the platform and the field already use, such as grapheme cluster, line fragment, Dynamic Type, main actor and p95. If a concept truly needs a new word, define it where it first appears.

Some shapes turn sentences into notes that the reader has to rebuild, so they stay out of every text.

- A "label: explanation" pair in place of a sentence.
- Clauses chained with semicolons.
- Dashes that join or list thoughts, whether an em dash or a hyphen or en dash with spaces around it. An en dash without spaces is fine between numbers, as in 1–16.
- Bold or headings on a short text. A heading helps someone navigate a long document, and bold marks a term where it is defined or a warning, not the start of every point.
- Lists for an argument. Use a list for parallel, independent items, a table for data with columns, and paragraphs for reasoning.

| Instead of | Write |
| --- | --- |
| `Streaming: append-only; earlier blocks never reflow.` | A streamed update appends text. Blocks above the last one keep their layout. |
| `The run (whose style the theme supplies) is cached — once.` | The theme supplies the style of each run, and the renderer caches it once. |
| `**Fix:** table links tappable again.` | A link in a table cell opens on the first tap. |

The README is the one exception to the rule on bold. An item of a list there may open with a short bold phrase, as READMEs on GitHub often do, and the prose check allows that in a README list item only.

The pictures of the README are uploads to the pull request that added them. GitHub shows an upload to everyone only while an issue, a pull request or a comment links to it (2026-12-24). A comment on that pull request therefore links to every picture, and nobody deletes it.

`make lint` and the pull request check reject semicolons, dashes, bold lead-ins and label pairs. They parse the Markdown and read only the text a reader sees, so code, link destinations and HTML never trip them. Someone else's words keep their own punctuation when you put them in quotation marks or a block quote. Whether a sentence reads well in one pass is for the author and the reviewer.

## Doc comments

Every public declaration has a DocC comment, and `check-swift` fails the lint without one. That includes declarations that are public without the keyword, which are the requirements of a public protocol, the members of a `public extension` and the cases of a public enum. A doc comment tells a caller what they can rely on.

- The summary is one sentence. For a type or a property, it is a noun phrase that says what the thing is. For a function, it is a verb phrase that says what the call does for the caller. It says something the name and the signature do not.
- The discussion gives the contract. It names units, such as points, UTF-16 offsets or characters, and bounds. It says what `nil` or an empty result means, which actor a call needs, how the cost grows with the size of the document when it does, and what happens on invalid input.
- `- Parameters:`, `- Returns:` and `- Throws:` cover every parameter, result and error whose meaning the summary leaves open. swift-format checks that they match the signature, and for a function with one parameter it wants the singular `- Parameter name:` instead of a `- Parameters:` list.
- A short code example shows the call when the correct use is not obvious from the signature.
- Links to other symbols use double backticks, so DocC can check them. A link that does not resolve fails the documentation build.

Do not echo the name. `/// The text.` above a property named `text` tells the reader nothing.

A public Rust item has a rustdoc comment, `///` on the item or `//!` at the top of its module or crate, held to the same standard. Rustdoc sections take the place of the DocC fields, so a function that can fail, panic or break memory safety says when under `# Errors`, `# Panics` or `# Safety`. The compiler's `missing_docs` lint fails the build when a public item has none, and `cargo xtask rust-source` holds rustdoc to the same prose rules.

An internal or private declaration gets a doc comment only when it carries a contract or a reason that the code cannot show. A doc comment documents a declaration at file or type scope, so `check-swift` rejects one inside a function body.

## Comments

Swift and Rust files contain no `//` or `/* */` comments, and `make lint` rejects them. In Rust, the one exception is a `// SAFETY:` comment on its own lines directly above the `unsafe` code it justifies, which states why that code is sound. Rustdoc is written as `///` and `//!` lines, never as a block comment. In Swift, two kinds of line stay because tools read them. One is `// swift-tools-version:` on the first line of a package manifest. The other is a swift-format directive written exactly as swift-format documents it, which is `// swift-format-ignore` or `// swift-format-ignore-file`, optionally followed by a colon and the names of rules. No file carries a license header, because the `LICENSE` file covers the whole repository.

YAML files, shell scripts and the Makefile contain no `#` comments either, apart from the version after a pinned action SHA. No tool can tell a comment from data reliably in those languages, so reviewers check this rule. The Gradle wrapper scripts stay as Gradle generates them.

Kotlin files and Gradle build scripts contain no `//` or `/* */` comments, and reviewers check that until a tool does. A public Kotlin declaration has a KDoc comment held to the same standard as DocC, and `make docs-android` fails without one.

The rule is strict because a rule that allows good comments cannot be checked, and in practice it lets every comment through. Most comments restate the code, drift away from it, or excuse a workaround that should have been fixed. The reason behind the code still has a place.

- A reason a caller needs goes in the declaration's doc comment.
- A workaround becomes a function whose name says what it works around. Its doc comment says why it exists and when it can go, such as the iOS version that fixes the underlying bug.
- A behavior that must not regress gets a test whose name states the behavior.
- The story of a change, the alternatives you rejected and how you measured them go in the commit message and the pull request.

## Messages the library prints or throws

An error description, a precondition message or a log line names what failed, the value involved and what to change. It uses the words of someone who never read the implementation. "The heading level is 7. Use a level from 1 to 6." helps the reader, and "invalid level" does not.

## Commits, pull requests and review replies

[CONTRIBUTING.md](../CONTRIBUTING.md) gives the shape of commits and pull requests. These rules cover how they read.

- Open with the outcome and the number that measures it, such as "A 300 KB document renders in 310 ms instead of 460 ms on an iPhone 17 simulator."
- Write in US English, such as color, behavior and license, in code and identifiers as well as on GitHub. `make lint` runs typos with the en-us locale and the British words that `.typos.toml` lists. A name that comes from Apple or a dependency keeps its spelling, such as `Task.isCancelled`.
- The work is the author's. Never write that someone asked for a change, that an agent acted on someone's behalf, or what was said in a private conversation, and never add a line that credits a tool or a model. Describe the task, the code and the result.
- Leave out what the reader would not miss, such as the steps you tried along the way or a list of every command you ran.
- Answer a review finding in one or two sentences. Say what you changed and in which commit, or why you did not change it.
- Give estimates in stars, from ★ for a small change to ★★★★★ for the hardest. Never estimate in hours, days or weeks, because effort does not map to calendar time.

## Issues

An issue tells someone who has never read the code what goes wrong. One problem takes one or two short sentences that say what a person sees and when. Add a small example if the reader needs one to picture it, and a number only if it changes what to do about the problem.

- Use words that someone who uses an app would use, not the names that the code gives its parts.
- Describe a behavior by what it does, never by the number of the pull request that added it.
- Keep related problems in one issue, as a list in its body with one item for each. When you find another one, edit that list instead of adding a comment, so the body alone says what is still wrong. If you cannot edit the issue, leave a comment, and a maintainer moves the problem into the list.
- Take an item out of the list when its fix lands.

The problems in these two examples are invented. The first one describes a quote that folds.

> Stale ink survives the epoch bump in the fold arm. Since #412 the last unit keeps its serial, so 7 of 64 probes at two widths show one row of glyphs too many.

The rewrite says what the reader of a document sees, and leaves the cause to the pull request that fixes it.

> When someone folds a long quote, its last line stays on the screen, on top of the text below, until they scroll.

The second one is a comment on an issue that already lists problems with footnotes.

> Update after the rerun. The late hint from the first table above also hits the marker path from #398, off by one unit in 3 of 40 runs, so the earlier conclusion needs a caveat.

It becomes one more item of that list, and nobody has to read the thread to understand it.

> - [ ] While a document is still arriving, a tap on a footnote number can open the next footnote.

[Issue #101](https://github.com/rorkai/rork-markdown/issues/101) has this form for a list of problems. [Issue #248](https://github.com/rorkai/rork-markdown/issues/248) describes a single one. It opens with what someone sees and when, and only then gives the cause and the fix, in the words of the code, for the person who works on it.

## Documents

Write a document only for what the code, its tests and its doc comments cannot hold. That is why a decision was made, a constraint set outside the repository, or an observation of an external tool or service. Date every observation, as in "(2026-12-09)", so a reader knows when to check it again. Say each thing once, in the document that owns it, and link to it from elsewhere. Plans, status reports and hand-off notes belong in issues and pull requests, not in documents.
