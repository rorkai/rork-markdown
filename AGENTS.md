# rork-markdown

rork-markdown is a Markdown rendering library for iOS, written from scratch in Swift. The repository is public. Its code, documents, commit messages, pull requests and review replies are all written for readers outside the team that maintains it.

These choices are settled. The library uses Swift 6 with complete strict concurrency checking, supports iOS 26 and later, lays out text with TextKit 2, builds with Swift Package Manager, and contains no C or C++ of its own. Its architecture is not settled yet, so treat the current package layout as a placeholder, not a design.

## Before you change anything

Run `make setup` once after cloning. It points Git at the hooks in `.githooks` and builds the check tools in `Tools`. `make check` runs everything CI runs, and [CONTRIBUTING.md](CONTRIBUTING.md) lists the other commands.

Read the documents that cover your change before you edit.

- [Docs/Writing.md](Docs/Writing.md) covers every comment, doc comment, document, commit message, pull request and review reply.
- [Docs/Engineering.md](Docs/Engineering.md) covers Swift, concurrency, TextKit 2, dependencies, performance, accessibility and text correctness.
- [Docs/Testing.md](Docs/Testing.md) covers how to prove a change and when a test earns its place.
- [Docs/CleanRoom.md](Docs/CleanRoom.md) covers what you may study and copy, and what must never enter the repository.
- [CONTRIBUTING.md](CONTRIBUTING.md) covers commits, pull requests and review.

The [pull-request](.agents/skills/pull-request/SKILL.md) skill takes a change from a branch to a pull request that is ready to merge.

## Rules for every change

- Write the code from scratch. Study other renderers for behaviour, test cases and benchmarks, but never copy, port or translate their source. The only exception is a dedicated pull request that a maintainer approves first, which adapts code under its licence and adds a `NOTICE` entry, as [Docs/CleanRoom.md](Docs/CleanRoom.md) describes.
- Keep everything private out. The repository never names the maintainers' internal products, services, infrastructure, people, customers or conversations, and never holds user data or internal links. The company name appears only as part of the package name.
- Fix the cause, not the place where the symptom showed up. Nearby code is not a specification, so do not copy a workaround because it is already there.
- Prove a change on its real surface before you open its pull request. That surface is the demo app on a simulator, the benchmark or the parity harness, as [Docs/Testing.md](Docs/Testing.md) explains. Add a test only when it fails without your change or covers logic nobody can check by reading it.
- Write no `//` or `/* */` comments. A reason a caller needs goes in a doc comment, and the history of a change goes in its commit message. `make lint` enforces this.
- Write every text for a reader who has none of your context. The work is the author's, so never write that someone asked for it, that an agent acted for someone, or what was said in a private conversation.
- Never bypass a hook with `--no-verify`, never force-push a branch under review, and never merge a pull request. A maintainer squash-merges it.
- Freeze a pull request's scope once it goes to final review. After that, only its own CI failures, review findings on its own change and merge conflicts go into it.
- Give estimates in stars, from ★ for a small change to ★★★★★ for the hardest, never in time.

## Reporting

When you report a task as done, compare what you did with everything you were asked to do and give the share achieved as a percentage. Name each part you skipped, narrowed or checked with a cheaper stand-in, such as a code review in place of a simulator run, and say why. Call it done only at 100%. If a step is blocked by a missing permission or approval, say so first.
