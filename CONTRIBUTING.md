# Contributing

Thank you for helping. The library is in early development, so open an issue before a large change and describe what you want to change and why. A small fix can go straight to a pull request.

## Set up

You need a Mac with Xcode 27.2 and an iOS 26 or later simulator runtime. The Android library also needs the Android SDK, which Gradle finds through `ANDROID_HOME` or through `sdk.dir` in `android/local.properties`. Once the SDK's licences are accepted, Gradle installs the SDK platform that the library compiles against. CI lints with Xcode 27.2. swift-format ships with Xcode and its output can change between versions, so format with the same Xcode.

The Rust crates also need rustup, which installs the toolchain that `rust-toolchain.toml` pins the first time Cargo runs. Every other command-line tool, including the JDK that Gradle runs on, comes from [mise](https://mise.jdx.dev), which `mise.toml` configures and `mise.lock` pins to exact versions with their checksums. Install mise 2026.11.14 or later. Swift and swift-format still come from Xcode. Gradle comes from the wrapper in `android/`, which downloads the pinned version the first time it runs and checks it against the SHA-256 in `gradle-wrapper.properties`.

Clone the repository, read `mise.toml`, and run `make setup` once. It installs the tools that `mise.toml` lists, then builds the check tools in `Tools` and sets Git's `core.hooksPath` to `.githooks`. The Makefile runs each pinned tool through `mise exec`, so you never need a version of your own. On Linux mise downloads cbindgen and checks it against the lockfile. Tools from your own global mise configuration need no entry in `mise.lock`, because only CI installs in locked mode, where a tool or platform that the lockfile lacks fails the build. cbindgen publishes no macOS binary (2026-12-10), so on macOS mise builds it from source with `cargo install --locked`, and Cargo checks the crate's checksum against the crates.io index instead of `mise.lock`. From then on, every commit lints the files as they are staged, not as they are in the working tree, and checks the commit message. Every push checks the message of each commit it sends, because a message cannot change after the push without a force-push.

| Command | What it does |
| --- | --- |
| `make format` | Formats the Swift sources in place. |
| `make lint` | Runs swift-format, then checks comments and documentation in Swift and Rust, and Markdown prose. |
| `make check-commits` | Checks the message of each commit on the branch that is not on `main`. |
| `make test-tools` | Runs the tests of the check tools. |
| `make build` | Builds the package for the iOS simulator. |
| `make test` | Runs the tests on the newest iPhone simulator, or on the one `DESTINATION` names. |
| `make docs` | Builds the DocC documentation and fails on any warning. |
| `make header` | Regenerates the C header of the FFI crate with cbindgen. |
| `make check-rust` | Checks Rust formatting, runs Clippy and the Rust tests, and fails if the C header does not match the FFI crate. |
| `make check-android` | Builds the Android library with Gradle, then runs its unit tests and Android lint. |
| `make check-header-import` | Type-checks a Swift file that uses every export and constant of the C header, so a header that Swift imports with the wrong types fails. |
| `make check` | Runs `lint`, `check-rust`, `check-header-import`, `check-android`, `test-tools`, `test` and `docs`. CI runs the same steps and also checks the pull request's title, description and commits. |

The Makefile runs Swift through `xcrun`. A standalone toolchain earlier on `PATH`, such as one installed by swiftly, fails to build against Xcode's SDK (2026-12-09).

## Commits

A commit subject follows [Conventional Commits](https://www.conventionalcommits.org). It starts with one of the types `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style` or `test`, and a scope in parentheses is optional. The subject has at most 72 characters and no full stop at the end.

The subject says what is different after the commit, with the number that measures it when there is one. `perf: a 300 KB document renders in 310 ms instead of 460 ms` tells a reader more than `perf: cache attribute runs`. The body explains why the change is needed and what you rejected, in plain sentences wrapped at 72 columns, as [Docs/Writing.md](Docs/Writing.md) describes.

A maintainer merges a pull request with a merge commit, so every commit on the branch lands in `main` as it is. Each one stands on its own, with a subject that follows these rules, a body that explains why, and nothing internal, as [Docs/CleanRoom.md](Docs/CleanRoom.md#nothing-internal) describes.

The `commit-msg` hook checks the subject and the prose. The `pre-push` hook and CI check every commit of a pull request the same way. Never skip a hook with `--no-verify`. If a hook is wrong, fix it in its own pull request.

## Pull requests

A pull request holds one change that a reviewer can understand in one sitting. A change to agent guidance or tooling does not ride along with a change to the library.

The title follows the commit subject rules, because it becomes the subject of the merge commit on `main`.

The description opens with one sentence of at most 40 words that says what is different after the pull request, with the number that measures it when there is one. Four sections follow under the headings Problem, Change, Testing and Known issues, in that order.

- Problem says what was wrong and how someone would notice.
- Change says what the pull request does about it, starting with what changes for apps that use the library.
- Testing says what you ran on the real surface and what it showed, as [Docs/Testing.md](Docs/Testing.md) describes. Quote only the lines of output that prove the point, in a code block.
- Known issues says what a reader will run into or has to decide on, such as a step that is still unverified. A gap that a review found in one of the checks goes in [issue #2](https://github.com/rorkai/rork-markdown/issues/2) instead. Write "None." when nothing is.

Each section needs text a reader can see, so a section that holds only an HTML comment or an empty code block fails the check. Use a table only for data with columns, such as before and after screenshots or benchmark numbers, and do not fold text away in a `<details>` block.

Keep the description to 250 words, code blocks included, and the code blocks to 20 lines in total. Pictures and link targets do not count. Most descriptions need half that. Leave out the steps you tried along the way, the file-by-file walk through the diff and anything else the reader would not miss. The template in `.github/pull_request_template.md` has this shape.

```md
A 300 KB document renders in 310 ms instead of 460 ms on an iPhone 17 simulator with iOS 26.5.

## Problem

Rendering recomputed the attributes of every text run, so a 300 KB document took 460 ms and froze scrolling when it arrived.

## Change

Runs that share a style now share one attribute dictionary. The rendered text and its layout do not change.

## Testing

The benchmark rendered the document in five alternating pairs of runs, with a median of 460 ms before and 310 ms after. The parity harness shows no differences on the shared documents.

## Known issues

None.
```

A change to how something looks carries screenshots of each changed state, in light and dark appearance and at a large text size. A performance claim carries before and after numbers from the benchmark.

CI runs the same check on every pull request. A pull request that a bot opens skips the check. Run the check before you push.

```sh
xcrun swift run --package-path Tools check-text pull-request --title "<title>" --body-file <file>
```

## Review

CI runs on every pull request and every push to `main`. Before a pull request is ready, Codex reviews the branch locally against the [review guidelines](AGENTS.md#review-guidelines) in `AGENTS.md`, as the [pull-request](.agents/skills/pull-request/SKILL.md) skill describes. Every finding gets a fix or a reason, in one or two sentences, and so does every comment a person leaves on the pull request. Fix findings in new commits and push them. Once review starts, never amend, rebase or force-push the branch, so that reviewers can see what changed since they last looked.

Once a pull request goes to final review, its scope is frozen. Only its own CI failures, review findings on its own change and merge conflicts go into it. A better idea or an adjacent bug becomes a separate pull request that lands after it.

A maintainer merges the pull request with a merge commit, which takes the pull request's title and description. The commits on the branch land in `main` unchanged.

## License

By contributing, you agree that your contribution is licensed under the Apache License 2.0, as section 5 of the [license](LICENSE) states.
