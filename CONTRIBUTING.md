# Contributing

Thank you for helping. The library is in early development, so open an issue before a large change and describe what you want to change and why. A small fix can go straight to a pull request.

## Set up

You need a Mac with Xcode 27.2 and an iOS 26 or later simulator runtime. The Android library also needs the Android SDK, which Gradle finds through `sdk.dir` in `android/local.properties` or through `ANDROID_HOME`. Once the SDK's licenses are accepted, Gradle installs the SDK platform that the library compiles against and the build tools that `android/gradle/libs.versions.toml` pins. It does not install the NDK pinned there, so `make install-ndk` does. CI lints with Xcode 27.2. swift-format ships with Xcode and its output can change between versions, so format with the same Xcode.

The Rust crates also need rustup, which installs the toolchain that `rust-toolchain.toml` pins the first time Cargo runs. Every other command-line tool, including the JDK that Gradle runs on, comes from [mise](https://mise.jdx.dev), which `mise.toml` configures and `mise.lock` pins to exact versions with their checksums. Install mise 2026.11.14 or later. Swift and swift-format still come from Xcode. Gradle comes from the wrapper in `android/`, which downloads the pinned version the first time it runs and checks it against the SHA-256 in `gradle-wrapper.properties`.

Clone the repository, read `mise.toml`, and run `make setup` once. It installs the tools that `mise.toml` lists, then builds the checks and sets Git's `core.hooksPath` to `.githooks`. The checks that every platform shares, for commit messages, pull requests, Markdown prose and Rust comments, live in the `xtask` crate and run as `cargo xtask <command>`. The checks of Swift comments and documentation live in the Swift package in `ios/Tools/CheckSwift`, because they parse Swift with swift-syntax. The Makefile runs each pinned tool through `mise exec`, so you never need a version of your own. On Linux mise downloads cbindgen and checks it against the lockfile. Tools from your own global mise configuration need no entry in `mise.lock`, because only CI installs in locked mode, where a tool or platform that the lockfile lacks fails the build. cbindgen publishes no macOS binary (2026-12-10), so on macOS mise builds it from source with `cargo install --locked`, and Cargo checks the crate's checksum against the crates.io index instead of `mise.lock`. From then on, every commit lints the files as they are staged, not as they are in the working tree, and checks the commit message. Every push checks the message of each commit it sends, because a message cannot change after the push without a force-push.

| Command | What it does |
| --- | --- |
| `make format` | Formats the Swift sources in place. |
| `make lint` | Runs swift-format, then checks comments and documentation in Swift and Rust, Markdown prose, and spelling in US English with typos. |
| `make check-commits` | Checks the message of each commit on the branch that is not on `main`. |
| `make test-check-swift` | Runs the tests of the Swift checks in `ios/Tools/CheckSwift`. |
| `make build` | Builds the package for the iOS simulator. |
| `make test` | Builds the tests with `make test-build`, then runs them on the newest iPhone simulator, or on the one `DESTINATION` names, and writes a result bundle to the path `TEST_RESULTS` names. |
| `make docs` | Builds the DocC documentation and fails on any warning. |
| `make docs-android` | Builds the documentation of the Android libraries from their KDoc with Dokka, and fails on any warning and on a public declaration without KDoc. |
| `make docs-site` | Runs `make docs` and `make docs-android`, then writes both with a first page into the static site for GitHub Pages in `.build/docs-site`. |
| `make xcframework` | Builds the core into `.build/xcframework/CRorkMarkdown.xcframework`, which the package links, with `LICENSE` and `NOTICE` next to its libraries, and fails if one of its libraries exports more than the C API. Run it before opening the package in Xcode. The targets that build the package run it first. |
| `make demo` | Builds the demo app in Release and opens it on the newest iPhone simulator, or on `SIMULATOR`, with the conversation that `DEMO_SCENARIO` names. |
| `make demo-android` | Builds the demo app for Android in Release, and installs it on the devices and emulators that adb finds. |
| `make benchmark-android` | Builds the benchmark app for Android in Release, runs it on the phone or emulator that `ANDROID_SERIAL` names, prints its results and removes it again, as [Testing.md](docs/Testing.md#the-benchmark-app-for-android) describes. `BENCHMARK_ARGUMENTS` picks the groups of measurements and their length. |
| `make document-geometry` | Writes where everything in a set of documents lies to the folder that `GEOMETRY` names, for a comparison before and after a change to the layout, as [Testing.md](docs/Testing.md#geometry-of-documents) describes. |
| `make header` | Regenerates the C header of the FFI crate with cbindgen. |
| `make fixtures` | Writes the patch fixtures in `fixtures/patches` and the display list fixtures in `fixtures/display-lists` again from their cases, and what a screen reader reads in the short documents in `fixtures/accessibility`. |
| `make documents` | Writes the shared benchmark documents in `fixtures/documents` again from their generator. |
| `make tables` | Downloads the pinned Unicode and HTML data into `.build` once, checks the SHA-256 of each file as it arrives, and writes the core's character tables again from it. CI keeps what the Makefile downloads between its runs. |
| `make check-rust` | Runs `check-spec`, `check-tables` and `check-notices`, checks Rust formatting, and runs Clippy and the Rust tests, the tests of the `xtask` checks included. It fails if the C header does not match the FFI crate, the patch fixtures do not match their cases, or the benchmark documents do not match their generator. |
| `make test-layout-release` | Runs the layout crate's tests with the release profile, whose link-time optimization the library ships with. |
| `make check-spec` | Downloads the CommonMark 0.31.2 spec and the GitHub Flavored Markdown 0.29.0.gfm.13 spec into `.build` once and checks their SHA-256. It fails if the core parser's blocks or inline content differ from comrak's on the CommonMark examples or the extension examples of GitHub Flavored Markdown, or if the parser streams any of them into another model than one push gives. |
| `make check-tables` | Downloads the same data as `make tables` and fails if the core's character tables differ from what `make tables` writes. |
| `make notices` | Writes the part of `NOTICE` that holds the license files of every crate that the C library compiles in, from the crates that `Cargo.lock` pins. |
| `make check-notices` | Fails if `NOTICE` differs from what `make notices` writes, such as after a dependency was added or updated. |
| `make fuzz` | Streams 1,000 seeded random documents into the core parser in random chunks and fails if a patch does not apply or the model differs from a parse of the text so far, as [Testing.md](docs/Testing.md#fuzzing) describes. `FUZZ_ARGUMENTS` picks the seed and the cases. |
| `make miri` | Installs the nightly toolchain that the Makefile pins, with Miri, and runs the tests of the FFI crate under Miri, as [Testing.md](docs/Testing.md#miri) describes. |
| `make install-ndk` | Installs the Android NDK that `android/gradle/libs.versions.toml` pins into the Android SDK, unless it is there. It needs the SDK's command-line tools. |
| `make maven-repository` | Runs `make install-ndk`. Builds the two Android libraries with their sources and their documentation into the Maven repository `.build/release/maven`, as the version that `RELEASE_VERSION` names. [Packaging.md](docs/Packaging.md#the-maven-artifacts) says how an app takes them from there. |
| `make check-android-release` | Runs `make maven-repository`, builds two empty apps with the libraries from there and runs them on the phone or emulator that `ANDROID_SERIAL` names, as [Packaging.md](docs/Packaging.md#the-maven-artifacts) describes. `make check` leaves it out. |
| `make check-android-signing` | Runs `make maven-repository`, and signs its files with a PGP key that it makes for this and deletes afterwards, as [Packaging.md](docs/Packaging.md#the-android-libraries) describes. It needs GnuPG. `make check` leaves it out. |
| `make check-android` | Runs `make maven-repository`, and builds the Rust core for Android on arm64, 32-bit ARM and x86-64 without optimization and the demo app with Gradle. Runs the library's unit tests, Android lint and the build of the documentation, and fails if the Maven repository holds a path of the machine that built it, or the release AAR a core that breaks a rule of [Packaging.md](docs/Packaging.md#the-android-library). |
| `make test-android` | Runs the tests of the Android library that need Android itself, on emulators with Android 10, 14 and 16, and those of the composable on Android 16. `ANDROID_VERSION` picks one of these versions, as in `make test-android ANDROID_VERSION=14`. `ANDROID_MODULE` picks `rork-markdown` or `rork-markdown-compose`. For `rork-markdown`, `ANDROID_VERSION` can also be 11, 12 or 13, as in the Nightly workflow. `SHARD=1/3` runs the first of three parts of the tests, as CI does. Installs the NDK and the emulator into the Android SDK, unless they are there. Gradle starts and stops the emulators itself. The first run downloads their system images, which are 2 GB on a Mac (2026-12-27). |
| `make test-newest-compose` | Runs the tests of the composable and of the Android demo app with the newest version of Compose, on an emulator with Android 16, as the Nightly workflow does. `make test-android` and `make check` leave it out. |
| `make check-header-import` | Type-checks a Swift file that uses every export and constant of the C header, so a header that Swift imports with the wrong types fails. |
| `make check-panics` | Makes each export of a Release build of the FFI crate panic once and checks what the export leaves behind, as [Testing.md](docs/Testing.md#panics) describes. |
| `make check-abi` | Builds its programs with `make check-abi-build`, then streams the shared documents through the C ABI into a Swift program on a simulator and fails if the text elements that it reads differ from those of a Rust program, as [Testing.md](docs/Testing.md#the-c-abi) describes. |
| `make check-link` | Builds an app that links the core next to a second Rust library and checks that each library keeps its own Rust runtime, which `make check-link-build` does alone, then runs the app on a simulator, as [Testing.md](docs/Testing.md#the-xcframework) describes. |
| `make check-release` | Builds the zip of a release and an empty app for each product that depends on it, then runs both on a simulator, without publishing anything. `RELEASE_VERSION` names the version. [Packaging.md](docs/Packaging.md#releasing) describes how to release. |
| `make check` | Runs `lint`, `check-rust`, `test-layout-release`, `check-header-import`, `check-panics`, `check-android`, `test-android`, `test-check-swift`, `test`, `check-abi`, `check-link` and `docs-site`. CI selects checks by path and also checks the pull request's title, description and commits. |

The Makefile runs Swift through `xcrun`. A standalone toolchain earlier on `PATH`, such as one installed by swiftly, fails to build against Xcode's SDK (2026-12-09).

## Commits

A commit subject follows [Conventional Commits](https://www.conventionalcommits.org). It starts with one of the types `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style` or `test`, and a scope in parentheses is optional. The subject has at most 72 characters and no full stop at the end.

The subject says what is different after the commit, with the number that measures it when there is one. `perf: a 300 KB document renders in 310 ms instead of 460 ms` tells a reader more than `perf: cache attribute runs`. The body explains why the change is needed and what you rejected, in plain sentences wrapped at 72 columns, as [docs/Writing.md](docs/Writing.md) describes.

A maintainer merges a pull request with a merge commit, so every commit on the branch lands in `main` as it is. Each one stands on its own, with a subject that follows these rules, a body that explains why, and nothing internal, as [docs/CleanRoom.md](docs/CleanRoom.md#nothing-internal) describes.

The `commit-msg` hook checks the subject and the prose. The `pre-push` hook and CI check every commit of a pull request the same way. Never skip a hook with `--no-verify`. If a hook is wrong, fix it in its own pull request.

## Pull requests

A pull request holds one change that a reviewer can understand in one sitting. A change to agent guidance or tooling does not ride along with a change to the library.

The title follows the commit subject rules, because it becomes the subject of the merge commit on `main`.

The description opens with a summary of one or two plain sentences and at most 40 words that says what the pull request does, with the number that measures it when there is one. The summary has no heading, label or bold, so it stands alone for someone skimming the list of pull requests. Three sections follow under the headings Problem, Solution and Verification, in that order, and an optional Notes section may close the description. It has no other headings and no bold run-in labels.

- Problem says what went wrong or was missing, and for whom. Link where it showed up, and say enough that the text stands without the link.
- Solution says what changed and why it is done this way, starting with what changes for apps that use the library. Name the alternative you rejected when a reviewer needs it to decide.
- Verification says where the change was checked and what was seen, with its numbers, as [docs/Testing.md](docs/Testing.md) describes. It never lists where the change was not checked. Screenshots and recordings go here, and quoted output keeps only the lines that prove the point, in a code block.
- Notes holds follow-up pull requests and the known limits of the change, such as an input it does not handle, in one sentence each. Leave the heading out when there is nothing to note.

The description never asks the reader to act. It holds no request to review or merge and nothing about who decided on the change. A finding you declined in review gets its reason in the review thread, and a gap that a review found in one of the checks goes in [issue #2](https://github.com/rorkai/rork-markdown/issues/2).

Write plain sentences. Use a list only for parallel items, at most three to a section, and a table only for data with columns, such as before and after screenshots or benchmark numbers. Do not fold text away in a `<details>` block. Each section needs text a reader can see, so a section that holds only an HTML comment or an empty code block fails the check. A small change keeps every required section and may give each one a single sentence.

Keep the description to 200 words and its code blocks to 20 lines in total. Code blocks, pictures, table markup and link targets do not count as words. Most descriptions need half that. Leave out the steps you tried along the way, the file-by-file walk through the diff and anything else the reader would not miss. The template in `.github/pull_request_template.md` has this shape.

```md
A 300 KB document renders in 310 ms instead of 460 ms on an iPhone 17 simulator with iOS 26.5.

## Problem

Rendering recomputed the attributes of every text run, so a 300 KB document took 460 ms and froze scrolling when it arrived.

## Solution

Runs that share a style now share one attribute dictionary. The rendered text and its layout do not change.

## Verification

The benchmark rendered the document in five alternating pairs of runs, with a median of 460 ms before and 310 ms after. The parity harness shows no differences on the shared documents.

## Notes

Runs inside table cells still compute their own attributes, and a follow-up pull request shares them as well.
```

A change to how something looks carries screenshots of each changed state, in light and dark appearance and at a large text size. A performance claim carries before and after numbers from the benchmark.

CI runs the same check on every pull request. A pull request that a bot opens skips the check. Run the check before you push.

```sh
cargo xtask pull-request --title "<title>" --body-file <file>
```

## Review

CI lints every pull request and every push to `main`. It selects platform checks from the entire pull request or the changes in the push. A change under `docs/` needs no simulator. A change to the Rust core runs the Rust, iOS and Android checks, a change to the shared documents and replies runs the same three, and a change to the shared patch fixtures runs the Rust and Android checks. An unfamiliar path runs every check.

Both required iOS checks report the result of the whole matrix. When iOS checks apply, look at the Tests and Integration jobs for each version to see which step failed. When they do not apply, both required checks confirm that CI skipped the matrix.

Before a pull request is ready, Codex reviews the branch locally against the [review guidelines](AGENTS.md#review-guidelines) in `AGENTS.md`, as the [pull-request](.agents/skills/pull-request/SKILL.md) skill describes. Every finding gets a fix or a reason, in one or two sentences, and so does every comment a person leaves on the pull request. Fix findings in new commits and push them. Once review starts, never amend, rebase or force-push the branch, so that reviewers can see what changed since they last looked.

Once a pull request goes to final review, its scope is frozen. Only its own CI failures, review findings on its own change and merge conflicts go into it. A better idea or an adjacent bug becomes a separate pull request that lands after it.

A maintainer merges the pull request with a merge commit, which takes the pull request's title and description. The commits on the branch land in `main` unchanged.

## License

By contributing, you agree that your contribution is licensed under the Apache License 2.0, as section 5 of the [license](LICENSE) states.
