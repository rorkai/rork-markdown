# rork-markdown

rork-markdown renders streaming Markdown and is written from scratch on one Rust core. It runs on iOS today, and Android, web and desktop versions are planned. The repository is public. Its code, documents, commit messages, pull requests and review replies are all written for readers outside the team that maintains it.

These choices are settled. A Rust core under `crates/` holds the parser, the streaming state, TeX math and the text layout, and exposes them through a C ABI. The core lays out the text, and TextKit 2 still lays out what the core cannot, such as a table cell with an image. The Swift package renders on top of the core, uses Swift 6 with complete strict concurrency checking, supports iOS 26 and later and builds with Swift Package Manager. The Android library builds with Gradle and the Android Gradle Plugin into an AAR, and its renderer can use the same core later.

The repository contains no C or C++ of its own. The C header that cbindgen generates for the core is one exception, and it holds only declarations. The other is the Metal Shading Language source of the iOS renderer's shaders in `ios/RorkMarkdown/Drawing/GlyphShaders.swift`, which the renderer compiles at run time. Rust crates take no build dependency on C either, such as `cc`, `cmake` or `bindgen`. The top-level folders are settled too. `crates/` holds only Rust, `ios/` holds the Swift package's sources, tests and demo apps, and `android/` holds the Gradle project. `xtask/` holds the repository checks that every platform shares, as a Rust crate that `cargo xtask` runs. Fixtures that tests in more than one language read live in `fixtures/`. `Package.swift` stays at the root, because Swift Package Manager installs a package by URL only from there. Beyond these choices the architecture is open, so treat the code inside these folders as a placeholder, not a design.

## Nothing internal

Nothing internal to the maintainers ever appears in this repository. That covers code, tests, examples, fixtures, documents, commit messages, pull request text, issues and review replies, and it rules out all of these.

- Internal products, services, vendors, infrastructure and stack.
- People, conversations and customer data.
- Thread IDs, machine paths and regions.
- The maintainers' history, such as earlier projects, incidents and decisions.

Use invented names such as `example.com` and Acme, and name the company only as part of the package name. Before you push, search everything you are about to publish for internal names.

## Before you change anything

Run `make setup` once after cloning. It installs the tools that `mise.toml` pins, points Git at the hooks in `.githooks` and builds the checks in `xtask` and `ios/CheckSwift`. `make check` runs the same lint, builds, tests and documentation build as CI, with the iOS tests on one simulator. CI also checks each pull request's title and description, and the message of each of its commits. [CONTRIBUTING.md](CONTRIBUTING.md) lists the other commands.

Read the documents that cover your change before you edit.

- [docs/Writing.md](docs/Writing.md) covers every comment, doc comment, document, commit message, pull request and review reply.
- [docs/Engineering.md](docs/Engineering.md) covers Rust, Swift, concurrency, TextKit 2, dependencies, the public API of each platform, performance, accessibility and text correctness.
- [docs/Testing.md](docs/Testing.md) covers how to prove a change and when a test earns its place.
- [docs/CleanRoom.md](docs/CleanRoom.md) covers what you may study and copy, and what must never enter the repository.
- [CONTRIBUTING.md](CONTRIBUTING.md) covers commits, pull requests and review.

The [pull-request](.agents/skills/pull-request/SKILL.md) skill takes a change from a branch to a pull request that is ready to merge.

## Rules for every change

- Write the code from scratch. Study other renderers for behavior, test cases and benchmarks, but never copy, port or translate their source. The only exception is a dedicated pull request that a maintainer approves first, which adapts code under its license and adds a `NOTICE` entry, as [docs/CleanRoom.md](docs/CleanRoom.md) describes.
- Fix the cause, not the place where the symptom showed up. Nearby code is not a specification, so do not copy a workaround because it is already there.
- Prove a change on its real surface before you open its pull request. That surface is the demo app on a simulator, the benchmark or the parity harness, as [docs/Testing.md](docs/Testing.md) explains. Add a test only when it fails without your change or covers logic nobody can check by reading it.
- Write no `//` or `/* */` comments in Swift, Rust or Kotlin. A reason a caller needs goes in a doc comment, and the history of a change goes in its commit message. The one exception is a `// SAFETY:` comment directly above the `unsafe` code it justifies. `make lint` enforces the rule in Swift and Rust, and reviewers enforce it in Kotlin.
- Write code, identifiers, tests, documents, commit messages and pull requests in US English, as [docs/Writing.md](docs/Writing.md#commits-pull-requests-and-review-replies) describes. `make lint` checks the spelling with typos.
- Write every text for a reader who has none of your context. The work is the author's, so never write that someone asked for it, that an agent acted for someone, or what was said in a private conversation, and never credit a tool or a model.
- Never bypass a hook with `--no-verify`, and never merge a pull request. A maintainer merges it with a merge commit, which takes the pull request's title and description.
- Every commit on a branch lands in `main` as it is, so each one stands on its own. It has a Conventional Commits subject, a message that explains why, and nothing internal. Once review starts, never rewrite the branch's commits or force-push it.
- Freeze a pull request's scope once it goes to final review. After that, only its own CI failures, review findings on its own change and merge conflicts go into it.
- Give estimates in stars, from ★ for a small change to ★★★★★ for the hardest, never in time.

## Review guidelines

`codex review` reads this file when it reviews a branch, as the [pull-request](.agents/skills/pull-request/SKILL.md) skill describes. Judge a change against these rules. The checks in `xtask` and `ios/CheckSwift` and swift-format already check formatting, spelling in files, `//` and `/* */` comments in Swift and Rust, missing doc comments on public API and the punctuation rules of [docs/Writing.md](docs/Writing.md), so leave those to CI.

### Prose

- Flag text that a reader outside the change cannot follow on the first read, such as an unexplained term, a stack of nouns that hides what happens, or an inline list of more than three items. [docs/Writing.md](docs/Writing.md#write-for-the-reader) gives the rules.
- Flag a heading or bold on a short text, a list used for an argument, and a fact that only restates the code.
- An observation of an external tool or service carries the date it was made.
- No text says that a person or an agent asked for the change, and no commit or pull request credits a tool or a model.
- Each commit on the branch stands on its own, with a message that explains why, because the merge commit brings every one into `main`.

### Code

- A doc comment, DocC in Swift and rustdoc in Rust, states what a caller can rely on and matches the code. That covers units, bounds, what an empty result means, the actor or thread a call needs, and what it throws, returns as an error or panics on.
- A name describes a role in established terms, not the history of how it came to be.
- A public name or signature follows its platform's guidelines, as the [Public API](docs/Engineering.md#public-api) rules describe. Flag a C ABI pointer whose ownership and lifetime its documentation does not state.
- In Swift, flag each of these.
  - `@unchecked Sendable`, `nonisolated(unsafe)` or `assumeIsolated` without a stated invariant.
  - A fixed delay used to order work.
  - TextKit 1 API, such as `NSLayoutManager`.
  - Text measured with a different engine than the one that draws it.
  - Offsets that mix UTF-16, scalar, UTF-8 and `Character` counts.
  - A range that can split a grapheme cluster.
- Flag C or C++ source other than the header cbindgen generates and the shader source in `GlyphShaders.swift`, and a Rust build dependency on C such as `cc`, `cmake` or `bindgen`.

### Nothing internal and clean room

- Flag as a P1 anything internal to the maintainers, as [Nothing internal](#nothing-internal) defines it, in the diff, a commit message or the pull request text. That includes a link that readers outside the maintainers cannot open, and an example that uses a real name where an invented one such as `example.com` or Acme would do.
- Flag code that looks copied, ported or translated from another project, as [docs/CleanRoom.md](docs/CleanRoom.md) describes.

### Comments that no tool checks

- YAML files, shell scripts, the Makefile and the hooks in `.githooks` hold no `#` comments, apart from a shebang line and the version after a pinned action SHA. The Gradle wrapper scripts `gradlew` and `gradlew.bat` stay as Gradle generates them.
- Kotlin files and Gradle build scripts hold no `//` or `/* */` comments. A public Kotlin declaration has a KDoc comment.

### Workflows

- Workflows run only on GitHub-hosted runners, pin every action to a full commit SHA and keep the default token read-only. Flag a self-hosted runner label, a `pull_request_target` trigger and an expression from the event payload used directly inside a `run` script.

## Reporting

When you report a task as done, compare what you did with everything you were asked to do and give the share achieved as a percentage. Name each part you skipped, narrowed or checked with a cheaper stand-in, such as a code review in place of a simulator run, and say why. Call it done only at 100%. If a step is blocked by a missing permission or approval, say so first.
