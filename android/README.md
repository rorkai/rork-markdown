# The Android library

The Android library is not released yet. Until it is, `make maven-repository` builds it into a local Maven repository, and the guides for [views](rork-markdown/Module.md#add-the-library) and for [Jetpack Compose](rork-markdown-compose/Module.md#add-the-library) add it to an app from there.

This folder holds the Gradle project of the library. The Rust core that parses Markdown and lays out its text is in `crates/`, and the build compiles it for each processor.

| Place | What lies there |
| --- | --- |
| `rork-markdown/` | The library, which Gradle builds into an AAR |
| `rork-markdown-compose/` | The composable for Jetpack Compose, which is an AAR of its own |
| `demo/` | An app that shows Markdown in the view of the library and in two lists of Jetpack Compose, one of which starts at its end and gets new text there |
| `benchmark/` | An app that measures the library on a phone |
| `checks/` | Two empty apps, a Gradle project of their own, that take the libraries from a Maven repository as an app outside this one does |
| `scripts/` | The shell scripts that build the core, install packages of the Android SDK, run the benchmark app and the empty apps, and sign the Maven artifacts |
| `gradle/` | The Gradle wrapper and the versions of all tools and dependencies |

The guide for the users of each library is its `Module.md`. `make docs-android` makes it the first page of the library in the documentation.

Inside the library, the package `com.rork.markdown` holds only what an app uses. The packages below it are internal.

- `core` calls the Rust core, which calls it back while it lays out text.
- `text` finds the fonts, the line breaks and the word breaks of the system, opens the font of formulas, and reads the text settings of the reader. It also turns the style of the app into the typefaces and the sizes of a document's text.
- `drawing` draws a document in the colors of the app's style and theme.
- `frames` keeps the text of the reader in its place from one frame to the next, and follows the end of a text that grows.
- `touch` scrolls wide tables and formulas under a finger, finds the links and the boxes of tasks there, and moves the focus of a keyboard through them.
- `selection` selects text under a finger or a mouse, with the handles and the toolbar, and copies it.
- `images` loads the images near the window through the app and draws them.
- `views` shows the views of the app that take the place of code, and measures them ahead of the screen.
- `accessibility` tells TalkBack what the text says, and turns formulas into words.
- `patches` reads the changes that the parser sends while a text grows.

Run these commands from the root of the repository.

| Command | What it does |
| --- | --- |
| `make check-android` | Builds and lints the library, runs its unit tests and checks the AAR |
| `make docs-android` | Builds the documentation from the guides and the KDoc into `android/build/dokka/html` |
| `make maven-repository` | Builds both libraries into a Maven repository in `.build/release/maven` |
| `make check-android-release` | Builds the empty apps with the libraries from the Maven repository, runs them on a connected device or emulator, and removes them afterwards |
| `make check-android-signing` | Signs the Maven artifacts with a key made for this, and checks the signatures |
| `make demo-android` | Builds the demo app and installs it on a connected device or emulator |
| `make benchmark-android` | Runs the benchmark app on a connected device or emulator, and removes it afterwards |
| `make test-android` | Runs the tests on emulators, which it installs first |

[CONTRIBUTING.md](../CONTRIBUTING.md) names the tools that you need. [Engineering.md](../docs/Engineering.md#kotlin-and-android) has the rules for the code, [Testing.md](../docs/Testing.md) those for tests, and [Packaging.md](../docs/Packaging.md) describes how the core gets into the AAR.
