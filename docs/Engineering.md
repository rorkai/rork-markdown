# Engineering

This document holds the standards that every change meets. It records what is settled. How the library is built from these parts is a design decision that lives in the code and its pull requests.

## Goals

- An update changes only the blocks that the new text touches, so its cost grows with the update and not with the document.
- Text that the reader has already seen stays where it is while new text arrives.
- Text keeps the platform's selection, Dynamic Type and accessibility.
- A code block of thousands of lines scrolls without stalling the main thread.
- TeX math is typeset in place, next to the text around it.
- Every platform shares the core, so a document reads the same on all of them. iOS has the only complete renderer today. The one for Android still lacks parts of it, and renderers for the web and the desktop are planned.

## Language and platform

- A Rust core in the crates under `crates/` holds the parser, the streaming state, TeX math and the text layout. One of those crates exposes the core through a C ABI, and the Swift package under `ios/` calls it. Drawing stays in Swift. Another, `crates/rork-markdown-android`, exposes the core to Kotlin through the Java Native Interface (JNI), and the Android library under `android/` calls it. Drawing stays in Kotlin there. Renderers for the other platforms can use the same core later.
- The Swift package uses the Swift 6 language mode with complete strict concurrency checking, and every warning is an error. The Makefile makes warnings errors with a build setting, not in `Package.swift`, because Xcode 26.6 suppresses the warnings of a package that an app depends on and fails when the package also makes them errors (2026-12-12). `Package.swift` turns on `ExistentialAny`, `MemberImportVisibility` and `InternalImportsByDefault`.
- iOS 26 is the minimum. Code needs no availability checks for older systems. Android 10, which is API level 29, is the minimum of the Android library. It is the first version with public API that names the files of the system's fonts and that keeps drawing commands in a `RenderNode`, and a renderer needs both.
- Swift Package Manager builds the Swift package from the `Package.swift` at the root, Cargo builds the crates, and Gradle with the Android Gradle Plugin builds the Android library into an AAR. The library ships no Xcode project. The benchmark app in `ios/Benchmark` and the demo app in `ios/Demo` each have one, because they run as apps on a simulator or a device, and so does the link check app in `ios/Checks/LinkCheck`, because only an app build shows how Xcode links the core next to another library. The workspace `ios/RorkMarkdown.xcworkspace` holds the package, the benchmark app and the demo app, so that one build of the library serves all three. [The README of `ios/`](../ios/README.md) lists what lies in each folder. The demo app for Android in `android/demo` and the benchmark app in `android/benchmark` are modules of the Gradle project, which builds them against the library's sources.
- The core ships to iOS as a static xcframework that hides its own Rust runtime. The script that builds it, `ios/Sources/CRorkMarkdown/build-xcframework.sh`, prelinks the core's Rust code with `ld -r` into one object that exports only the C API, keeps the Rust runtime local and leaves no Rust symbol undefined. It fails the build when the library exports anything beyond the C API, so an app can link the core next to any other Rust library. It also fails when the library holds a path of the machine that built it. [Packaging](Packaging.md) explains why.
- The core ships to Android as a shared library in the AAR, one each for arm64, 32-bit ARM and x86-64. Each exports only `JNI_OnLoad`, so it cannot clash with another library in the app. [Packaging](Packaging.md#the-android-library) describes how the AAR gets them and what `make check-android` checks.
- The Android library uses Kotlin's explicit API mode, so every public declaration states its visibility, and every Kotlin warning is an error.
- The repository contains no C, C++ or Objective-C of its own. The one exception is the C header that cbindgen generates from the FFI crate, and it holds only declarations.
- No crate has a build dependency that compiles C or generates bindings from it, such as `cc`, `cmake` or `bindgen`. A dependency that bundles C code breaks the rule as well.
- The core lays out all text, and the library uses no TextKit. Only the tests lay out text with TextKit 2, to compare the core with it. Reading the `layoutManager` of a `UITextView` switches that view to TextKit 1 for good (2026-12-09), so nothing touches `NSLayoutManager` or other TextKit 1 API.

## Safety

- Force unwraps, `try!` and implicitly unwrapped optionals are not allowed, and swift-format rejects them. State an invariant with `guard` and handle the failure. Use `preconditionFailure` only for a programming error inside the library, with a message that names the broken assumption.
- No input crashes or hangs the library. A document of any size or nesting depth renders in time and memory that grow in proportion to its length. [SECURITY.md](../SECURITY.md) lists what counts as a vulnerability.
- Only a crate that exports functions to another language, such as the FFI crate behind the C ABI, holds `unsafe` code. Every other crate starts with `#![forbid(unsafe_code)]`.

## Concurrency

- Types that touch UIKit views are isolated to the main actor. Values that cross between actors are `Sendable`.
- `@unchecked Sendable`, `nonisolated(unsafe)` and `assumeIsolated` need a doc comment on the declaration that states the invariant that makes them safe. They never exist only to silence a diagnostic.
- Work is never ordered with fixed delays such as `Task.sleep` or `asyncAfter`. An order that depends on timing breaks on a busy device, and tests cannot control it. Inject the clock or the queue instead.
- A result computed for older input never replaces the result for newer input.

## Text layout

- The engine that measures text is the engine that draws it. A frame measured with another engine, such as `boundingRect` or Core Text, and drawn with the core misplaces lines and clips glyphs. If two engines are unavoidable, a test compares their results on the text-correctness corpus.
- Every offset names its unit. UTF-16 offsets, as in `NSRange`, Unicode scalar offsets, UTF-8 offsets and `Character` offsets differ for any text outside ASCII. Convert at one boundary, and test the conversion with emoji, combining marks and CJK.
- A range never splits a grapheme cluster. Streamed chunks, animated ranges, style runs and hit-test results start and end on cluster boundaries. The one exception is a line that starts inside a cluster, between a space and a combining mark or joiner after it, where a hit test can return the line's start.
- Text identity is compared by Unicode scalars. Swift's `==` on `String` uses canonical equivalence, so some distinct characters compare equal.
- A change of appearance, contrast or size class updates colors without parsing or laying out the document again.
- Line height comes from the theme and scales with Dynamic Type. Fallback fonts for scripts such as Burmese, Tibetan and Devanagari are taller than the primary font, and their lines must neither overlap nor clip.

## Dependencies

Each dependency costs supply chain risk, an API that can break, build time in every app that uses the library, and a license obligation. The library therefore has few, and each one earns its place.

- A new dependency arrives in its own pull request. The description says what it does, why the platform or a small amount of our own code cannot do it, its license, and how it changes build time and binary size.
- Its license is compatible with Apache 2.0, such as MIT, BSD or Apache 2.0. A dependency that only tests use never ships in the library, so it may also use a weak copyleft license such as the Eclipse Public License 2.0.
- A crate that the C library compiles in needs a license file, and `NOTICE` holds that file. `make notices` writes the crates' part of `NOTICE` from the normal dependencies of the FFI crate, without procedural macros, and `make check-notices`, which `make check-rust` runs, fails when `NOTICE` differs from what it writes. The entries above that part are written by hand. The one for the Rust standard library names a release, and the check fails when `rust-toolchain.toml` pins another one, but only a person can check which crates of the standard library the symbols of each XCFramework slice name. The HarfBuzz entries follow the HarfBuzz release that HarfRust's README says it matches.
- Public API never exposes a dependency's types. `InternalImportsByDefault` makes each import internal unless it is marked otherwise. The Android artifact for Jetpack Compose is the exception, because an app hands it types of Compose, such as a `Modifier`.
- The library depends on other packages through a semantic version range, so apps can resolve them next to their own dependencies.
- Tools that only maintainers run live in the `xtask` crate and the `ios/Tools/CheckSwift` package, and their lockfiles pin exact versions.
- Command-line tools that the build runs, such as cbindgen, are pinned in `mise.toml`, and `mise.lock` records the checksum of each download. A new tool or version changes both files in one pull request, because CI installs in locked mode and fails on a tool or platform that the lockfile lacks. Rust comes from `rust-toolchain.toml` and Swift from Xcode instead. Gradle comes from the wrapper in `android/gradle/wrapper`, which pins its version and the SHA-256 of its download, and `android/gradle/libs.versions.toml` pins the versions of the Android Gradle Plugin, the Android NDK and the SDK's build tools.

The Swift package has no dependencies today. The Android library depends only on the Kotlin standard library, which the Android Gradle Plugin adds to every Kotlin module. Its unit tests use kotlin-test with JUnit Jupiter 6. Its tests on emulators use the runner of AndroidX Test, which brings JUnit 4, and show texts in the `RecyclerView` of AndroidX. `android/rork-markdown-compose` is an artifact of its own, so that only apps with Jetpack Compose get its one dependency, Compose Foundation. It asks for version 1.7.0 or later, because the state of a list can take a new place in the middle of a frame since then. Its tests run with that version, and the demo app uses a newer one, so CI tries both. The compiler plugin of Compose has to have the version of the Kotlin compiler, which the Android Gradle Plugin brings. `android/gradle/libs.versions.toml` pins the versions of JUnit Jupiter, the runner, `RecyclerView` and Compose, and the Kotlin Gradle Plugin sets kotlin-test to the version of the Kotlin compiler (2026-12-10). Dokka writes the documentation of both artifacts and no part of it reaches an app. The checks parse what they read with maintained parsers. The `xtask` crate depends on comrak for Markdown, on the lexer of the Rust compiler, which ra-ap-rustc_lexer publishes, for Rust, and on read-fonts for the math font that its math commands lay out with. comrak is also the reference parser that `make check-spec` compares the core with. The `ios/Tools/CheckSwift` package depends on swift-syntax for Swift. None of them ship to apps that use the library.

The Rust core has no dependencies either. What CommonMark needs to know about single characters, such as which ones are punctuation and what each one folds to, comes from tables in `crates/rork-markdown-core/src/characters/tables.rs`. So do the Wide and Fullwidth characters of `EastAsianWidth.txt`, which the core counts as a full em when it measures text for height estimates. `make tables` writes that file from the Unicode Character Database 18.0.0 and from the HTML Standard's `entities.json`, which the Makefile pins by version and SHA-256. `make check-tables` fails when the committed file differs from what the generator writes. A new Unicode version changes `UNICODE_VERSION` and the checksum of each Unicode file in the Makefile, the tables and the version in `NOTICE` in one pull request.

The crate behind the Android library, `crates/rork-markdown-android`, depends on the core, the layout crate and read-fonts, which the layout crate already brings in and which finds the tables in a font file. It declares the few functions of JNI and of the NDK that it calls by hand, because a crate for JNI would bring a procedural macro and its dependencies into the build.

The math crate in `crates/rork-markdown-math` has no dependencies either, and it forbids unsafe code like the core. It reads TeX into math lists and writes MathML, the accessibility tree and the spoken form, as [Math.md](Math.md#math-lists) describes. Only the layout crate's `math` module, the C ABI and the checks call it yet. Its command table is `symbols.txt`, and `make math-tables` writes it, together with Unicode's `MathClass-15.txt`, into `src/symbols/tables.rs`. `make check-math-tables` fails when the committed file differs from what the generator writes.

The layout crate in `crates/rork-markdown-layout`, which the renderer calls through the C ABI, lays out a paragraph into the line groups of a display list. It finds the bidi levels of a paragraph with parley_engine and where its lines can break with ICU4X's line segmenter, as [TextEngine.md](TextEngine.md#line-breaking-and-bidi) describes, reads the tables of the fonts that the platform chooses with read-fonts and shapes text with HarfRust. parley_engine brings ICU4X's line segmenter and Unicode properties. The crate reads a character's bidi class and line break class, and the four-letter code of each script, from ICU4X's properties itself. It reads the usual script of a language from the data of ICU4X's locale fallback, which the line segmenter brings. Its `geometry` module finds carets, selections and the rectangles of text in a display list, with grapheme clusters from ICU4X's segmenter. Its `content` module depends on the core and splits the document that a parser holds into the text elements that lay out on their own, and its `block_text` module builds the text of each with the attributes of a style. Its `math` module typesets the math crate's math lists by TeX's rules with the math font's MATH table, as [Math.md](Math.md#layout) describes. Its `font_state` module holds the fonts that the platform adds and the platform's answers about them, and lays out paragraphs and table rows with them. It asks the platform through Rust traits, so a binding for another language needs no C types. Its `collection` module places the documents and the views of an app in a scrolling list, and keeps the place of the reader while they change. It reads the 4-byte words of a line group as bytes with bytemuck, because the crate forbids unsafe code. These crates and every crate they depend on use licenses that are compatible with Apache 2.0.

## Public API

Every public API follows the canonical guidelines of its platform, so that it reads like the platform's own frameworks. The sections below name those guidelines and say what they mean for this library, without repeating them.

- The public surface stays small. Swift's `package` access shares code between the modules of this package without making it public. A member that is public only because UIKit calls it, such as a requirement of `UITextInput`, is marked `@_spi(UIKit)`, which keeps it out of the documentation and out of code completion in an app. Rust's `pub(crate)` keeps code inside its crate, and Kotlin's `internal` keeps it inside its Gradle module for Kotlin callers, although Java code can still reach it.
- Every public declaration is documented, as [Writing.md](Writing.md#doc-comments) describes.
- A concept takes the name its platform already gives it. When the platforms agree on a name, every language uses it, such as `finish` for the call that ends a document.
- Before 1.0, a breaking change is allowed and the pull request says so. From 1.0 on, a breaking change waits for a major version, and each release is compared with the previous one for breaking changes.

### Rust

The crates follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/). A pull request that adds or changes a public item goes through their [checklist](https://rust-lang.github.io/api-guidelines/checklist.html).

- A type that needs no arguments to build has `new` and implements `Default`. Other constructors start with `with_` or `from_`. A conversion between two types that has one obvious result implements `From` or `TryFrom` instead of an `as` cast or a method of its own. A conversion with several possible results, such as a document to HTML or to plain text, is a method named for its result.
- A getter has no `get_` prefix. A method named `get` takes a key and returns an `Option`, as `slice::get` does.
- Every public type implements `Debug`. A type that holds data, such as the document model, also implements `Clone`, `PartialEq` and `Eq`, and `Hash`, `Ord` or `Default` when the type has an obvious meaning for it.
- A function that can reject its arguments returns a `Result` whose error type implements `std::error::Error`. The check belongs in the core, so that the C ABI and the platforms do not each repeat it.
- A function whose result must not be dropped, such as one that returns a patch, is `#[must_use]`, unless its return type already is, as `Result` is.
- The documentation of a crate that other Rust code depends on, and of each type that a caller starts from, has an example that runs as a doctest. A crate built only as a static library for the C ABI has no doctests.

### C ABI

The C ABI of the FFI crate in `crates/rork-markdown-ffi` follows no outside guideline, so these rules define it.

- Every symbol starts with the prefix rmd, written `rmd_` for functions, `Rmd` for types and `RMD_` for constants and macros.
- A function that acts on an object is named `rmd_<object>_<verb>`, such as `rmd_parser_append`. An object that the caller creates has `rmd_<object>_create`, and every object that the caller owns has `rmd_<object>_free`, including one that another call returns, such as a buffer.
- The documentation of every pointer parameter says who owns what it points to and for how long. An input is borrowed for the duration of the call, and the library keeps no pointer to it. A free function is the exception, because it takes ownership of the object and clears the caller's pointer, so the caller never uses that object again. It does so whatever status it returns, except for `RMD_RECURSIVE_CALL`. The layout of a document and a store of recent layouts answer with that status when one of their callbacks tries to free them, and the object and the pointer stay as they are. A callback of a layout job leaves the job alone. An output that returns an object, such as a parser or a buffer, passes ownership to the caller when the call returns `RMD_OK`, and its documentation names the function that frees it. An output that points into an object, such as the bytes of a buffer, is borrowed from that object, and its documentation says until when it stays valid. Storage that the caller passes in for the call to fill stays the caller's.
- A function that keeps a callback for later calls takes a context pointer with it, as `rmd_font_state_add_font` does with a font source. Such a function is the other exception to borrowing, because it owns the context from the moment it begins, whatever status it returns. The library hands the context to a release callback once it no longer needs it, never passes null to a release callback, and documents the threads that each callback runs on.
- Every function except `rmd_abi_version` returns an `RmdStatus` and writes its results through parameters whose names start with `out_`.
- A value from a fixed set, such as a status or an export format, has a `typedef` of its own.

### Swift

The Swift package follows the [Swift API Design Guidelines](https://www.swift.org/documentation/api-design-guidelines/), and it uses the names that SwiftUI, UIKit and TextKit already give the same thing.

- A call site reads as a phrase. The first argument has no label when it completes the base name, as in `markdownCodeHighlighter(_:)`. A label names the role of an argument that the base name does not give, with a preposition when the argument completes a phrase, as in `highlights(for:)` and `append(_:to:)`, and with a noun otherwise, as in `border(_:width:)`.
- A modifier that SwiftUI and a type such as `MarkdownBlock` or `MarkdownTable` both have keeps SwiftUI's name and argument labels, such as `padding(_:_:)`, `border(_:width:)` and `foregroundStyle(_:)`. A `View` modifier that only Markdown views read starts with `markdown`, even when SwiftUI has a similar one, as `markdownTextSelection(_:)` does next to `textSelection(_:)`.
- A style is a protocol with `makeBody(configuration:)` and a `Configuration` type, and a modifier applies it, as `ButtonStyle` and `buttonStyle(_:)` do. A protocol that puts a UIKit view into a Markdown view follows `UIViewRepresentable`, with `UIViewType` and `makeUIView`.
- A Boolean property reads as an assertion, such as `isComplete`. A setting that shows or hides a part of a block takes a `Visibility` in a modifier whose name ends in `Visibility`, as `toolbarVisibility(_:for:)` does.
- A range of text is a `Range<String.Index>`. `NSRange` and UTF-16 offsets appear only where a UIKit protocol requires them.
- A value that a caller's own code receives as input, such as the code that a highlighter colors, has a public initializer, so the caller can create one in a test. A style's configuration has none, as in SwiftUI.

### Kotlin and Android

The Android library follows the [Kotlin coding conventions](https://kotlinlang.org/docs/coding-conventions.html) and Kotlin's [guidelines for library authors](https://kotlinlang.org/docs/api-guidelines-introduction.html). A type that Android code works with, such as a view or a listener, also follows the [Android API guidelines](https://source.android.com/docs/setup/contribute/api-guidelines).

- Explicit API mode is on, so every public declaration states its visibility, and its type wherever the mode requires one.
- The package `com.rork.markdown` holds only what an app uses. Everything else is internal and lies in the packages below it, which [android/README.md](../android/README.md) lists.
- What only the artifacts of this library share is public in Kotlin, because `internal` ends at the artifact. It carries `@InternalMarkdownApi`, which Kotlin code of an app cannot use by accident and which keeps it out of the documentation. Java ignores that annotation, so a member also carries `@JvmSynthetic`, which hides it there.
- Dokka builds the documentation from the KDoc, and fails for a public declaration without one. `equals`, `hashCode` and `toString` carry `@suppress` instead, because the KDoc of their class says how it compares.
- Public API holds no `data class`, because a new constructor property changes its constructor and its `copy` function and breaks binary compatibility. A public class that callers compare by value implements `equals`, `hashCode` and `toString` itself, unless it is a value class, whose equality the compiler provides.
- A value that is cheap to read is a property, and an `is` prefix names a Boolean property. A function that does work is named for that work, such as `create` or `compute`, never `get`.
- A constructor or a function with default arguments that Java code can call is annotated `@JvmOverloads`, so Java callers can leave out the trailing arguments too. Where Kotlin rejects the annotation, as on an interface or abstract function, the function has no default arguments.
- A callback type has a singular name that ends in `Callback` or `Listener`, and its functions start with `on`.
- Kotlin calls the core only through the internal object `CoreLibrary`, whose functions `crates/rork-markdown-android` registers while the library loads. If the two declare a function differently, the library does not load. A panic in the core reaches Kotlin as an `IllegalStateException`.
- The core calls Kotlin only through the internal object `CoreCallbacks`, on the thread that lays out, which must be a thread of the virtual machine. An exception there ends the layout and reaches the Kotlin code that asked for it.
- A class that owns a Rust object keeps its address in a `CoreObject`, which frees the object once, and holds itself reachable until each call returns. Otherwise the garbage collector could free the object during the call.
- `AndroidFont` tells which font draws a piece of text, because the core shapes with the bytes of that font. The core maps the font files of the system itself. For a font of the app it reads the bytes where Android has them, because the app can change its own file, and a mapped file that shrinks ends the process. A `TextTypeface` keeps such fonts for as long as a style or a `FontState` has it, and the core keeps each `Font` that it reads, because Android frees the bytes with that object. `Typeface.create` keeps the styled typeface that it returns until the process ends, so a typeface with a known family gets its styles from `Typeface.CustomFallbackBuilder` instead. From Android 12 on it asks Android's own shaper. Android 10 and 11 have only the font matcher of the NDK for this, which `crates/rork-markdown-android` calls. The matcher does not replace the shaper on later versions. Scripts such as Arabic and Thai have a compact font, which presses its marks into the height of a Latin line, and an elegant one, which does not. The matcher always gives the compact one, even after `AFontMatcher_setFamilyVariant` asked for the other (Android 10 and 14, 2026-12-27), while `TextView` takes the elegant one since Android 15.
- `FontState` holds the fonts that the core lays out text in. It has no `close`, because several threads can lay out in it at the same time, and one of them could still run when another closed it. After the garbage collector finds that nothing uses it, the next `CoreObject` that the library creates frees its memory.
- Every call of a `MarkdownDocument` belongs on the main thread, and so does the `document` of a `MarkdownView`. On another thread they throw an `IllegalStateException`. No call of a document can therefore run while another one closes it, so a document has a `close`. It holds no `Context`, because an app can keep it in a `ViewModel`, which outlives the activity.

### Web

There is no web package yet. When one comes, it is written in TypeScript and follows the W3C [Web Platform Design Principles](https://www.w3.org/TR/design-principles/) and the naming of the DOM.

- Names follow the DOM's [casing rules](https://www.w3.org/TR/design-principles/#casing-rules). Methods and properties are camel case, classes are Pascal case, and events are lowercase words run together, such as `contentchange`. An initialism stays in capitals unless it starts a method or property name, as in `innerHTML`.
- A class that holds state has a constructor, and a page creates it with `new`.
- Optional arguments go in an options dictionary. An asynchronous call returns a `Promise` and accepts an `AbortSignal` in that dictionary when it can be canceled.
- Offsets count UTF-16 code units, as offsets into DOM strings do.

## Performance

Language models stream about 300 to 530 characters per second, in updates about 80 ms apart (measured 2026-12). The renderer keeps up on the main thread while the reader scrolls, so these budgets apply to every change.

- No main-thread stall is longer than one frame while text streams in or scrolls, which is 8.3 ms on a 120 Hz display.
- The work for a streamed update grows with the size of the update, not the size of the document, with these exceptions:
  - The `Markdown` view checks that new text starts with the previous text. It compares the previous text's bytes in about 6 µs per 300 KB on a Mac with an M5 Max (2026-12-12).
  - An append to an open paragraph lays out the whole paragraph, or the whole list item or quote that holds it, because [real ones are short](TextEngine.md#streaming).
  - An append to an open formula parses and lays out the whole formula, because an append can change all of it. [Math.md's limits](Math.md#limits) bound that work at 8,192 UTF-16 code units of source, and a formula past a limit lays out as text.
  - Closing a display formula that interrupted a paragraph or a table reads the formula's lines again once, because the parser keeps that block open in case the formula falls back, as [Math.md's known gaps](Math.md#known-gaps) describe.
  - While a screen reader is on, an append to an open list, table or block of code goes over all the parts of that block that the screen reader stops at, because a new item changes how many the list has. It reads the text of the changed ones only. On a Mac with an M5 Max, a list of 321 KB with 6,000 items takes 0.9 ms, the 1,000 rows of `table-1000` take 0.13 ms and the 2,000 lines of `code-2000` take 0.01 ms (2026-12-29).
- Time and memory grow linearly with the input. Ten times the input takes about ten times as long.
- Memory from an earlier render is released once a newer render replaces it.
- On the shared benchmark documents, rork-markdown is never slower than the renderers the benchmark compares it with, measured the same way on the same device.

The core parser also has absolute budgets on the shared documents in `fixtures/documents`. They apply on an iPhone.

- An append into a 318 KB document, `mixed`, `steps` or `math`, takes at most 50 µs at the median and 250 µs at the 99th percentile, with math off or on.
- An append into the 400-line code block of `code-400` takes at most 20 µs at the median and 100 µs at the 99th percentile.
- A 318 KB document parses in at most 10 ms when it arrives in one append.
- The parser adds at most 800 KB to a stripped app, and the layout at most another 2 MB.

`make benchmark-core` checks the first three on the machine that builds it and fails when a document goes over one. The benchmark app's `core-appends` scenario checks them on an iPhone through the C ABI, as [Testing.md](Testing.md#benchmarks) describes. On an iPhone 17 Pro with iOS 27.0.1, every document kept every budget with math off and on in three launches (2026-12-19). The slowest was `mixed` with math on, at 1.3 µs per append at the median, 3.8 µs at the 99th percentile and 5.3 ms in one append. The link map of that build puts the core at 2,477,459 bytes of the app, of which 548,716 lie within reach of the parser's functions, as [Testing.md](Testing.md#binary-size) describes.

A pull request that claims a speedup or touches code that runs for every streamed update shows before and after numbers, measured as [Testing.md](Testing.md#benchmarks) describes.

## Accessibility

Every feature works with these settings, and a pull request that changes rendering says which of them it checked.

- Dynamic Type at every size, from the smallest to the largest accessibility size. Text, line heights, spacing and images scale together.
- VoiceOver. Headings are headings and tell their level, links can be activated, lists and tables can be navigated, a nested list tells its level, a quote tells where it starts, images read their alternative text, and code reads as text. The level of a heading is an attribute of its label, and what VoiceOver says for a nested list, a quote or a task is the value of an element. The label stays the text that the reader sees and copies. VoiceOver cannot select text in the view, so the entries of the edit menu are custom actions of the elements whose text the reader can select, in the category of edit actions. A link that is an element of its own in a sentence has none, because the element of the sentence has them.
- TalkBack. It reads the same parts as VoiceOver, and a pull request that changes them says what TalkBack read. Android has no level for a heading. Each link is a part of its own that says "Link", and the start of a quote is the state of its part. A button above code that copied its code has the state "Copied" for a while. As with VoiceOver, the entries of the menu of selected text are custom actions of the parts whose text the reader can select. A view of the app in place of a block of code says what the app gave it, or else reads the code.
- A keyboard, on Android. Tab and the arrow keys reach all that reacts to a tap, and Enter and Space do what a tap does. The part with the focus has the color of selected text behind it. A view of the app in the text takes its turn where it is, and shows its own focus.
- Bold Text, Increase Contrast, Reduce Motion and Smart Invert. Formulas keep their regular weight under Bold Text, because the system's math font has no bold face. Animations that move or scale content stop when Reduce Motion is on. The fade of streamed text stays, because it moves nothing, and Apple recommends fades [in place of such animations](https://developer.apple.com/design/human-interface-guidelines/accessibility) (read 2026-12-24). On Android, "Remove animations" stops the fade too, because that setting is about all animations. Images keep their colors under Smart Invert. The contrast setting of Android 14 and later makes borders, rules and fills stronger where a style sets no color, and the secondary color of the theme comes closer to that of the text. The rule beside a quote gets stronger too, unlike on iOS, because Android can give both texts the same color then.
- Light and dark appearance, switched while the view is on screen.
- Selection and copy, which return the text the reader sees. A formula is the exception, because it copies as its TeX source with the delimiters of the text.

## Languages

The commands of a link's menu, the Copy action for text and what VoiceOver reads for a copy button, a nested list and the start of a quote are in `ios/Sources/RorkMarkdown/Localizable.xcstrings`. Code reads them with `String(localized: "Copy Link", bundle: #bundle)`. iOS takes their language from the app and not from the phone, so an app that exists only in English keeps an English menu on a German phone, as it does for the system's own menus.

- Use the word that iOS shows for the same command. The catalog has the words of iOS 27.2 (2026-12-23), where a code block's button reads "Copy" and then "Copied". The word for a quote is that of VoiceOver's rotor, and the words for a level are those that VoiceOver reads for a folder inside another in the Files app (iOS 27.2, 2026-12-24).
- Add a language only if iOS has every word of the catalog in it. In an app in any other language, iOS takes the reader's next language that the catalog has, or English, as it does for its own menus. A catalog with a part of the words would give a menu in two languages.
- A word that belongs to the text, such as "checked" for a task, follows the text's language and stays out of the catalog. A level and the start of a quote describe the layout, so they are in the catalog. VoiceOver says the level of a heading in its own words.
- A regional variant with the same words as its language, such as Canadian French, needs no entry.

The Android library has its words in `android/rork-markdown/src/main/res/values*/strings.xml`, in the same 49 languages besides English. An app can replace each of them by a string resource of the same name. The words for a quote, for "Copied", for "Share" and for the menu of a link are those of iOS, and the word for a link is the noun in them. For "Copy" and "Select text" it takes the words of Android itself.

## Text correctness

The renderer is correct for all the text people write, not only English. Every rendering change holds for these cases, and [Testing.md](Testing.md#test-categories) turns them into tests.

- CJK text, with line breaks that follow Chinese and Japanese rules, alone and mixed with Latin text.
- Complex scripts such as Burmese, Devanagari, Thai and Tibetan, whose glyphs stack and reach above and below the Latin line height.
- Right-to-left text in Arabic, Hebrew and Persian, mixed with left-to-right runs. A paragraph takes its direction from its first strong character, and code stays left to right.
- Emoji with the variation selectors U+FE0E and U+FE0F, ZWJ sequences, skin tone modifiers, flags and keycaps.
- Combining marks, tabs, CRLF line endings, the separators U+2028 and U+2029, and very long lines.
