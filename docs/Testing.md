# Testing

## Prove the change on its real surface

A change is proven by running it where people meet it, before its pull request opens. Unit tests you wrote are not that run.

- A change to how something looks or behaves runs in the demo app on a simulator or an emulator. The pull request shows a screenshot or a recording of each changed state.
- A change that claims a speedup, or touches code that runs for every streamed update, runs the benchmark before and after.
- A change to what the library renders for some input runs the parity harness on the shared documents. The pull request names each difference it keeps on purpose.
- A change to tooling, configuration or documentation is proven by running it. A new or changed check adds a sample it rejects and a sample it accepts to its tests, which `make check-rust` runs for the `xtask` crate and `make test-check-swift` runs for `ios/Tools/CheckSwift`, so the pull request does not need to paste their output.

The demo app, the benchmark and the parity harness are built along with the library. Until a surface exists, the pull request says what stood in for it.

Run on iOS 26, the oldest supported version, and on the newest version that CI tests. Text layout differs between iOS releases, and a fix verified on one can fail on the other.

## When a test earns its place

Add a test when it fails without your change, such as a regression test for a bug you fixed, or when it covers logic with branches or state that nobody can check by reading it. Do not add a test for coverage, to mirror a neighboring file, or because a review bot asked for one. A test that cannot fail for a reason someone could ship costs time on every run and protects nothing.

Swift tests use Swift Testing. Kotlin unit tests use kotlin-test with JUnit Jupiter and run on the JVM. They call the real core, which Gradle builds for the computer that runs them, and the JVM checks each JNI call with `-Xcheck:jni`. A Kotlin test that needs Android itself lives in `src/androidTest` instead and runs with JUnit 4 on emulators. Its name has no spaces, because Android 10 does not load such names. Each change runs the tests on Android 10, 14 and 16, and the Nightly workflow runs them on Android 11, 12 and 13. They do not run on Android 12L (API level 32). The library has no code for that version alone, and Android has the same fonts, text layout and edge effects there as in Android 12 (compared in the sources of both, 2026-12-31). The tests of the composable run only on Android 16, because it adds nothing that depends on the version of Android. They use the oldest version of Compose that it supports. The Nightly workflow runs them again with the newest one that builds with the Android SDK of the project, because Compose changes how it reuses and measures views. The demo app uses that version too, and its test in the same job fails if the composable no longer recognizes the usual handler of links. The emulators draw in software, as `android/gradle.properties` sets. With the graphics chip of a Mac, an emulator sometimes starts without a feature that its saved state needs, and then stops (emulator 37.3.10, 2026-12-27). Only one emulator runs its tests at a time. When all three ran at once, a GitHub runner with 16 GB had less than 1 GB left (2026-12-29). So CI gives each version several jobs, and each job runs a part of the tests on an emulator of its own. The test runner picks the part of a test by its name, so a new test needs no entry anywhere. At the end, `android/scripts/check-test-count.sh` counts the different tests in all results. It fails if a version has fewer of them than the sources have `@Test`. After its tests, Gradle prints the ten that took the most time. If a job fails, GitHub keeps what its emulator logged during each test for three days, in an artifact whose name starts with `device-log`. These are the messages of Android and of the test app, such as a report about an app that does not respond. Before the first test, the test runner closes a dialog about an app that does not respond, because the dialog would keep the focus from the window of every test. A test that reads the clipboard or presses a key calls `waitForFocus` first, because Android lets only an app with the focus read the clipboard and sends keys to no other window. Both modules of the library use this test runner, so it lies in `src/sharedTest` of the first one. Every test is deterministic. A test never waits for a fixed time. Inject the clock or the queue that the code uses instead. Swift Testing runs tests at the same time on one main actor, so tests that share state of the process go in one suite with the `.serialized` trait. A time limit fails a test that only waited its turn, so a test bounds its wait by a count of events instead. A test's name states the behavior it protects, such as `@Test("A tap on the last column of a link in a table cell opens the link")`.

Check the heights of cells with a `UIHostingConfiguration` in an app. UIKit measures the cells of a list again at most twice between two commits of the app, and the test runner has no app. So a list there follows only the first two changes of height in its life, even for plain SwiftUI views. In an app the cells follow their content while the list rests (iOS 26.5 and 27.2, 2026-12-26). When a row appears, it can miss a change that falls into the layout pass of the cell. After 20 instant jumps, 116 of 159 rows kept an earlier height if a wrapped UIKit view changed its height three times in that pass (iOS 26.5, 2026-12-24).

## Test categories

A change that touches one of the areas below adds to the tests of its category, on the surface named for it.

| Category | What the test does | Surface |
| --- | --- | --- |
| Measuring and drawing | Compares each line's position and the reserved frame with an unclipped reference drawing. | Pixel comparison |
| Line height and Dynamic Type | Renders every block type at the smallest, the default and the largest text size, checks baseline distances against the theme, and counts ink that overlaps the next line. | Unit test and pixel count |
| Scripts and fallback fonts | Runs the text-correctness corpus through every other category. | Pixel comparison |
| Offsets and text identity | Runs each offset conversion over surrogate pairs, clusters and glyphs that span a boundary, and compares text by scalars. | Unit test |
| Colors and traits | Switches an installed view between light, dark and Increase Contrast, changes its size class, and expects new colors without a new render. | Simulator test |
| Streaming | Replays recorded streams in 80 ms chunks and checks that text shown earlier stays where it was, across links, tables, escapes and CRLF. | Unit test and simulator replay |
| Long code blocks | Jumps through 1,000 highlighted lines and checks each visible line against the reference. | Pixel comparison and benchmark |
| Hit-testing | Taps every painted pixel of each link, edge columns included, in text and in table cells, and checks that plain text next to a link opens nothing. | Unit test |
| Tables | Covers image cells, empty cells, right-to-left alignment and 1,000 rows. | Pixel comparison and benchmark |
| Animation and scrolling | Grows content inside a spring animation and while scrolling, and checks that decorations do not animate with it. | Unit test and recording |
| Scheduling | Schedules renders out of order, taps during a pending render, and sends an empty document mid-render, all on injected queues. | Unit test |
| Memory and lifetime | Checks that earlier renders are freed after 20 streamed updates and that peak memory stays proportional to the document. | Unit test and benchmark |
| Scaling | Checks that ten times the input takes about ten times as long. | Benchmark |
| Copy and export | Compares the copied text of selections over a set of documents with the expected text. | Unit test |
| Parser conformance | Compares parsing with a reference parser on the shared documents and the specification examples. | Unit test |
| Accessibility | Checks VoiceOver elements, traits and reading order, and the behavior under Reduce Motion, Bold Text and Smart Invert. | Simulator test |

The text-correctness corpus is the set of documents that these tests render. It lives in `ios/Tests/RorkMarkdownTests/Fixtures/TextCorrectness.json`, and the layout tests run each entry in a paragraph, a heading, a list item followed by another item, and a quote. It covers these cases, and its text follows the fixture rules in [CleanRoom.md](CleanRoom.md#nothing-internal).

- Scripts with their own line breaking and shaping, which are CJK, Burmese, Devanagari, Thai and Tibetan.
- Right-to-left scripts, which are Arabic with lām-alif ligatures, Hebrew, and Persian with the zero-width non-joiner U+200C that keeps two letters from joining.
- Emoji, with the presentation selectors U+FE0E and U+FE0F, sequences joined by the zero-width joiner U+200D, skin tones, flags and keycaps.
- Stacked combining marks.
- Characters that break or space lines in unusual ways, which are the line separator U+2028, the next-line character U+0085, form feeds and tabs.

Fixtures live in a `Fixtures` directory next to the tests that read them. Fixtures that tests in more than one language read, such as the patch cases, live in `fixtures/` at the root. So do cases that each platform has to agree on, such as where a caret stops in right-to-left text. Git stores everything under either kind of directory byte for byte, so a CRLF fixture keeps its line endings. The prose check skips those files because they are input, not prose.

Pixel comparisons depend on the simulator model, the iOS version and the fonts it ships, so each reference image names the simulator and runtime that produced it.

## The demo app

The demo app in `ios/Demo` shows the `Markdown` view in a chat, the way an app uses the package. `make demo` builds it in Release and opens it on the newest iPhone simulator or on `SIMULATOR`. `DEMO_SCENARIO` picks the conversation it opens with, and its Scenarios menu switches to another one.

| Scenario | What it shows |
| --- | --- |
| `chat` | A finished document with headings, lists, a quote, code blocks and a thematic break. |
| `streaming` | A document that streams in 32 characters every 80 ms. |
| `long` | A document of about 34 KB, which shows its last screen in its first frame. |
| `rtl` | An Arabic document in a right-to-left layout. |
| `styled` | Custom styles for each kind of block, text attributes and block spacing. |
| `history` | The latest 20 of 120 messages, with a button above them that shows 20 earlier ones. |
| `code` | A document with Swift and Python code that streams in, colored by a small highlighter. |
| `blocks` | A document that streams in with a bar chart and a terminal, which the app's own views draw in place of two code blocks. |
| `tables` | A document that streams in with a table of wrapped text, a table of aligned numbers and a table that scrolls sideways. |
| `math` | A document that streams in with formulas in its text, in a list and in a quote, and with prices that stay text. |
| `images` | A document that streams in with images that a view of the app draws. |
| `readme` | The text at the top of the README, which streams in with a formula, a table and a code block. |

The sample documents are invented, and their links point only to example.com.

`StreamingDocument.swift` is the example that the overview of the DocC documentation quotes and the README links to. It is a file of the app so that it always compiles. A change to it goes into the overview as well.

The demo app for Android in `android/demo` shows a `MarkdownView` in a `ScrollView`, with texts that show whole or in pieces, in the look of the theme or in a style with typefaces, sizes and colors of its own. `make demo-android` builds it in Release, where R8 shrinks it as in an app from a store, and installs it on every device and emulator that adb finds. A button opens the same texts as the rows of a `LazyColumn`, for the composable of the library.

## Benchmarks

Performance numbers in a pull request come from a benchmark, measured this way.

- Build in the Release configuration, and run on the same named device or simulator and iOS version before and after the change.
- Alternate the before and after builds instead of running one after the other. Run at least five pairs and report the median and the range.
- Measure on an otherwise idle machine, and say so in the pull request when the machine was busy.

A timing from a simulator compares two versions of the code. It says nothing about how fast a phone is, so name the hardware with every number.

The benchmark app in `ios/Benchmark` streams and scrolls documents in a collection view, the way a chat shows its messages. It adds the package by path and gives its own code the package's name, so it can drive the package's internal layout API directly. Xcode 26.6 takes that name from the folder of the checkout (2026-12-24), and the project derives it the same way. Each message keeps a `MarkdownDocument`, and the collection view sizes its rows from the documents as [Sizing rows](TextEngine.md#sizing-rows) describes, so no cell sizes itself. `make benchmark` builds it in Release, runs it on the newest iPhone simulator or on `SIMULATOR`, and prints one `BENCHMARK` line of JSON for each scenario that draws. `BENCHMARK_ARGUMENTS="-scenario stream-code,scroll-long -seconds 20"` picks the scenarios and how long each one runs. `-highlight 1` colors the code of `stream-code` and `stream-long-code` with a highlighter that matches a regular expression over each block. The result then gives the number of calls, their total time and the longest call, and the median and longest time that a code line waits after it ends until a call that includes it returns. `-fade 1` fades in what a streamed message gains, except in the SwiftUI scenarios. `-code-lines 2000` sets the length of the code block of `stream-code`, and `-card-lines 60` sets the number of lines in each code card of `card-sideways` and `scroll-cards`. `-table-columns 8` sets the number of columns of the table of 1,000 rows, which has 4 by default and scrolls sideways on a phone with 8. `-renderer` draws the code blocks at the top level of every document with a cheap view of the app's own. With `closed`, a card that names the language and counts the lines replaces each block once it closes. With `streaming`, a SwiftUI view lists the lines as they arrive, with an `Equatable` view for each line. With `uikit`, a UIKit view adds a text layer for each line as the text arrives. `-select 1` selects all the text of the last message once it shows, the way a reader holds a selection while a document streams. The result then gives the length of the selection when the run ends, which is zero for a run that lost it. The SwiftUI scenarios ignore it. `-math 0` turns math off in `stream-math`, `stream-math-limits`, `scroll-math` and `scroll-math-chat`, so that the formulas show as TeX source and a second run shows what math adds. `-rows` shows the messages in other rows, so that the same run compares them. With `view`, a `MarkdownView` fills the row, whose height still comes from the document. With `self-sizing`, the cell measures the `MarkdownView` instead, and with `swiftui`, the cell hosts a `Markdown` view. With `scroll-view`, the package's internal `MarkdownScrollView` takes the place of the collection view in the scenarios that stream, scroll and fling. These rows draw code blocks with the built-in block and without a highlighter, and images as their alternative text. Use them with the scenarios that stream, scroll and fling, because `card-sideways`, `resize-long` and `-select` need the internal view.

The documents are synthetic. Each scenario lays out its finished messages in the background before it starts, the way an app lays out a conversation as it loads. `scroll-transcript-cold` and `scroll-up-transcript` create the documents as the run starts, so they lay out in the background while the run measures. The SwiftUI scenarios lay out each message only once its view shows it. Streaming reveals 40 UTF-16 code units every 80 ms, about 500 characters per second, and follows the end of the document. These are the scenarios.

| Scenario | What it does |
| --- | --- |
| `stream-long` | Streams the last part of a 318 KB document after 20 short messages |
| `stream-long-swiftui` | Streams the same document as text into `Markdown` views in a SwiftUI scroll view, through the core parser |
| `stream-code` | Streams a code block of 400 lines |
| `stream-long-code` | Streams the last part of a code block of about 1 MB after 20 short messages |
| `stream-long-html` | Streams the last part of an HTML block of about 64 KB after 20 short messages |
| `stream-scripts` | Streams Japanese and Burmese paragraphs |
| `stream-table` | Streams a table of 50 rows and 8 columns |
| `stream-math` | Streams a document of 5,700 characters with 150 formulas after 20 short messages, through the core parser. Its formulas, list items and paragraphs are about as many and as long as those of a real reply of a language model that is full of math |
| `stream-math-limits` | Streams a paragraph with 50 formulas in its text and then an alignment with as many rows as fit into 8,192 characters, the length of the longest formula that typesets, the same way |
| `stream-long-table` | Streams the last part of a table of 1,000 rows after 20 short messages. Its last column holds sentences |
| `scroll-transcript` | Scrolls down and back up through 200 finished messages at 2,400 points per second, after laying them out in the background |
| `scroll-transcript-cold` | Scrolls through the same messages while they lay out in the background, and lays out the first screen of each row that the collection view prefetches |
| `scroll-up-transcript` | Opens 200 messages at their end while they lay out in the background, and scrolls up toward the top at 2,400 points per second. Every 16th reply is a list of six Japanese paragraphs of 1,000 to 2,000 characters. The rows keep the text at the top of the screen in place |
| `fling-transcript` | Flings through the same messages, laid out the same way. Each fling starts at 10,000 points per second and slows down at a scroll view's normal deceleration rate until it drops below 100 points per second. The flings turn at each end of the conversation |
| `fling-reversal` | Flings through the first 40 of those messages with a long document after the 14th and the 28th. A fling toward the end that the run works toward starts at 10,000 points per second and a fling back at 7,000, and each turns once it slows below 3,000. Reaching an end makes the other end the goal |
| `scroll-long` | Scrolls down and back up through the finished 318 KB document |
| `scroll-math` | Scrolls down and back up through the finished `math` document of `fixtures/documents`, which holds formulas in almost every paragraph |
| `scroll-math-chat` | Scrolls down and back up through eight finished documents like that of `stream-math`, 1,200 formulas in all, each with other letters in its formulas |
| `scroll-long-table` | Scrolls down and back up through the finished table of 1,000 rows |
| `restyle-long` | Scrolls through the document of `scroll-long` and switches its text between two sizes every second |
| `resize-long` | Shows the same document a third of the way down, at rest, and switches its width between the full width and 40 points less every second, as a rotation does. The row keeps the text at the top of the screen in place |
| `scroll-paragraph` | Scrolls down from the top of a finished document that is one paragraph of about 325,000 UTF-16 code units. A run of the default length ends before the end of the paragraph |
| `dark-mode-transcript` | Shows the 200 messages a third of the way down, at rest, and switches between light and dark mode every second. The run sets the appearance of the collection view, so it measures the library's switch without the status bar update that a view controller's switch adds |
| `relayout-markers` | Runs four phases on a document whose sections each hold a red emoji above a block in the link color and a code block whose code is a green emoji, so that a screen recording shows tiles and code cards that come apart. It switches the text size while it scrolls down and up, makes a paragraph on screen longer and shorter, removes the document's last section and adds it again, and switches between light and dark mode beside a code block. A square in the top right corner shows the phase in its color |
| `card-sideways` | Drags the code of the card with the most of it on screen sideways at 1,200 points per second for a quarter of a second, lets it slow down at a scroll view's normal deceleration rate, and drags it back the other way, in a conversation whose replies each hold two code cards of 12 lines wider than the screen. Whenever the code rests at its start, the next drag first pulls it past its start for a quarter of a second, as far as a scroll view's rubber band lets a finger at that speed pull it, and lets it spring back |
| `scroll-cards` | Scrolls down and back up through the same conversation at 2,400 points per second |
| `scroll-images` | Scrolls down and back up at 2,400 points per second through a conversation whose replies each hold ten photos that a renderer of the app draws. The photos are in memory from the start. Before it scrolls, the run makes the views of ten photos and gives the main thread's CPU time for the first of them, and the median and the longest time of the others |
| `open-long-swiftui` | Opens the finished 318 KB document below a short question in a SwiftUI scroll view that shows its end |
| `open-tables-swiftui` | Opens a finished document of 349 KB of release notes with tables and links the same way |
| `open-long-table-swiftui` | Opens the finished table of 1,000 rows the same way |
| `core-appends` | Streams each document in `fixtures/documents` through the core's C ABI as `make benchmark-core` does, and draws nothing |
| `core-formulas` | Lays out formulas in the core against the budgets of [Math.md](Math.md#budgets), and draws nothing |
| `core-layout` | Lays out each document in `fixtures/documents`, and draws nothing |
| `document-geometry` | Writes where everything in a set of documents lies to files, as [Geometry of documents](#geometry-of-documents) describes, and measures nothing |

From its first drag on, `card-sideways` also counts its frames and those among them that left part of the code blank. The result also gives the footprint when the first drag started and at its peak.

Each result of a scenario that draws gives the hitch time in milliseconds per second of the run, the longest gap between two frames, and the longest time the main thread stayed busy before its run loop slept again. A frame counts as a hitch when it arrives more than one and a half frame durations after the one before it. Measuring starts one second into each run. In `stream-math` and `stream-math-limits` the document starts to stream only then, and measuring goes on for half a second after its last update, so the result covers every formula.

The busy time comes twice, as wall time and as the CPU time of the main thread, and each comes with the number of busy periods longer than 8.3 ms, one frame at 120 Hz. On a loaded Mac the simulator's main thread waits for a CPU, so wall time grows with the load while CPU time does not. Report both, with the machine's load average.

Each result of a scenario that draws also gives the CPU time that the main thread and all threads of the process took while the run measured. Compare them only between runs of the same length.

A streaming scenario also gives the median and the longest CPU time that the main thread spends on one streamed update, from reading the added text to applying the change to the layout. In `stream-long-swiftui` these times cover only the change of the text, because SwiftUI applies it to the view in a later layout pass, so compare its busy times instead.

The `open` scenarios add their document half a second into the measurement and end three seconds after it, so their longest busy time is the longest the main thread stalls while the document opens.

`restyle-long` and `resize-long` also time each change of the text size or the width. The result gives the median and the longest time until a UI update first commits with every visible row showing the change, and the median and the longest time until the whole document is laid out again. A row shows the change once the text in its visible part is laid out at the new size or width. The times leave out the views that a renderer draws for code blocks. The result also counts the changes that missed either point before the next change or the end of the run.

Most of the frame that adds the `Markdown` view is SwiftUI's work to insert the row, which takes at least as long for an empty `UIViewRepresentable`. On an iPhone 17 Pro with iOS 27.0.1, SwiftUI's work in that frame took 2.0 to 3.5 ms of the main thread's CPU time, and the library's own work took 1.2 to 1.4 ms (2026-12-15).

Every scenario that draws, except `scroll-transcript-cold`, `scroll-up-transcript` and the SwiftUI scenarios, also gives the time from creating its messages until all of them are laid out, which is the wait before the run starts.

Each result of a scenario that draws also gives the process's footprint when the run ends and its peak since launch, from the kernel's footprint ledger, in megabytes of 1,048,576 bytes. `heapBytes` is the memory that `malloc` has handed out when the run ends. It leaves out the pixels of tiles, so it shows what the documents themselves keep.

Every result also gives the device's thermal state and whether Low Power Mode was on, from `ProcessInfo`, when the run started and when it ended. The first reading comes before the warm-up. The core scenarios give them once for the whole run, in their last line. The system can slow the device as its thermal state rises and in Low Power Mode, so compare runs only when they started and ended in the same states.

A collection view scenario also counts its rows that show a height other than their text's. After each UI update commits, the run compares the height of every visible row with its document's height, rounded up to whole pixels, while that height is no longer an estimate. A row that differs by half a pixel or more is stale in that frame. The result gives the stale rows summed over the frames, the most frames in a row that one row stayed stale, and the number of times a height change resized a row. When the run ends, it lays out the collection view and counts the rows still stale and the rows whose height is still an estimate. A host that resizes rows in the change handler shows no stale row. Without that invalidation, a cold scroll on an iPhone 16 Pro Max simulator with iOS 27.2 showed 1,331 stale row frames and ended with 200 stale rows (2026-12-18). The check runs in a `UIUpdateLink` action after the commit, because UIKit lays out in the UI update and not when the run loop is about to wait.

`scroll-up-transcript` also measures how the text at the top of the screen moves. When a row's height changes, the run keeps the row at the top of the screen where it was, and a row that lays out more of its text above that place scrolls the conversation by the distance that the text moved. After each UI update commits, the run finds the first layout fragment at the top of the screen and compares where it shows with where it showed after the update before, less the distance that the run scrolled. The comparisons start with the run, because the rows of a conversation that opens settle their heights mostly in its first second. The result counts them and the frames among them in which the fragment moved by more than a point. Of those frames, it counts the ones in which the fragment moved inside its row and, apart from them, the ones in the first second. It also gives the largest move and the sum of the moves. `-keep-place 0` turns off keeping the text in place, so the run shows how far that text moves in a host that only resizes its rows. Every collection view scenario also gives the sum and the largest of the height changes that resized a row, without their signs.

`make benchmark-core` measures the core parser alone, in a Release build on the machine that runs it. It streams each document in `fixtures/documents` in appends of 24 to 42 bytes, finishes it and writes a snapshot, then parses the document again in one append. It prints one `BENCHMARK` line of JSON for each document, with the median over five runs of these numbers.

- The time an append takes at the median, at the 99th percentile and at the longest.
- The time to parse the whole document in one append, to finish it after the stream and to write a snapshot of it.
- The bytes that the core's buffers reserve once the document is finished.
- The same append times, the one-shot parse time per byte and the reserved bytes at 1, 2, 4, 8 and 16 times the document's size. If time and memory grow linearly, the times per append and per byte stay flat while the bytes grow with the size.

`BENCHMARK_CORE_ARGUMENTS="-document mixed,steps -runs 9"` picks the documents and the number of runs, and `-math all` streams every document with each TeX delimiter read as math, which is off by default. The program exits with a failure when a document goes over a budget in [Engineering.md](Engineering.md#performance). On a Mac with Apple silicon, times come in steps of about 42 ns (2026-12-12), so an append time there is a multiple of that step.

The shared documents are synthetic. A seeded generator in `crates/rork-markdown-benchmark` writes them, `make documents` writes them again, and `make check-rust` fails if the committed ones differ from what it writes. These are the documents.

| Document | What it holds |
| --- | --- |
| `mixed` | A 318 KB document of many short sections, each with a heading, paragraphs and one other block. Some paragraphs are Japanese. |
| `steps` | A 318 KB document that is one numbered list, whose steps each hold a code block |
| `math` | A 318 KB document of short sections whose prose holds inline formulas, prices and shell variables, each with a display formula, a math fence, a list or a quote |
| `code-400` | One code block of 400 lines |
| `code-2000` | One code block of 2,000 lines |
| `table-1000` | One table of 1,000 rows, which the core reads as a paragraph until it parses tables |
| `paragraph` | One paragraph of 64 KB on a single line |

The benchmark app's `core-appends` scenario streams the same documents on a phone or a simulator through the C ABI, on the main actor where the library appends. It streams `mixed` once to warm up, then each document five times with math off and five times with math on, and gives the same times as `make benchmark-core` at the documents' own size. Like every scenario that measures the core, it prints a `BENCHMARK` line for each measurement and ends with one that lists the budgets it went over. The [layout budget](TextEngineMeasurements.md#budgets) compares two builds, so the last line of `core-layout` leaves the budgets out. To run it on an iPhone, build the app in Release for devices with your development team, install it with `xcrun devicectl device install app`, and launch it with `xcrun devicectl device process launch --console` and the arguments `-scenario core-appends`.

`core-layout` times the layout of a document's text, 370 points wide at the standard text size. It parses each document in `fixtures/documents` whole and with math off, because `core-formulas` measures formulas, then lays out its first 800 points on the main actor, as a view's first draw does for a document that it parses there. A view parses a document of 40,960 bytes or more off the main actor and lays out its first screen in a job, and each of these documents except `code-400` is that long, so this time measures the core's work and not the time until text shows. It lays out the whole document in a second document, in the job that runs off the main actor, and stops the time once the last result is in place. Neither time includes the parse. Each runs five times, and the line gives the medians. It also gives the number of the document's text elements, the parts of its blocks that lay out on their own such as a list's items. An element of more than 2,048 UTF-16 code units of source waits for the job, as it does on screen, so the first 800 points of `paragraph` take almost no time. The job for the whole document prepares what drawing reads first, as it does on screen. The first 800 points lay out without any of it.

`core-formulas` measures the formula budgets of [Math.md](Math.md#budgets) without drawing. It lays out each formula as a paragraph of its own, 370 points wide, in a font state that holds the system fonts at 17 points and STIX Two Math at the size that matches the system font's x-height. Launch it on its own, so that its first formula is the first of the process. These are its measurements.

- The first formula, `x^2 + y^2 = z^2`, timed from creating the math font, in a state that has already laid out text in the system fonts. It then does the same in 20 fresh states.
- A paragraph of one letter without a formula, laid out 200 times.
- Each distinct formula of `crates/rork-markdown-math/tests/corpus.txt` and `crates/rork-markdown-layout/tests/math/formulas.txt` once. A pass that lays each one out while it is open warms the state first, because the core keeps only the boxes of closed formulas. Formulas that show their source are counted and left out of the times.
- Twenty formulas at each of three lengths that [Math.md](Math.md#what-model-replies-contain) measured, 152 code units inline and 314 and 1,520 code units in display. Each joins as many corpus formulas as fit within its length, inline ones by commas and display ones by `\\` as rows, and leaves out those with a `\tag`, which would tag a row.
- An open display formula of 8,192 code units made of rows of corpus formulas. The parser's appends that end in its last 512 bytes are timed over five streams, and the formula is laid out 20 times while it is open.

### The benchmark app for Android

`make benchmark-android` measures the Android library on a phone. It builds the app in `android/benchmark` in Release, where R8 shrinks it as in an app from a store, and runs `android/scripts/benchmark.sh`. The script installs the app, starts it and prints one `BENCHMARK` line of JSON for each result. At the end it removes the app again, also when the run fails. `ANDROID_SERIAL` names the phone when adb finds more than one device. The phone needs Android 12 or later, because earlier versions do not tell the app the deadline of a frame. It has to stay unlocked, and nobody may touch its screen during the run.

The app measures these groups in this order.

| Group | What it measures |
| --- | --- |
| `memory` | The memory of the app before it opens a text of 300,000 characters, with the text open, after flings through it and after closing it |
| `layout` | The time to lay out the whole of one paragraph of 500 to 32,000 characters in Latin, Arabic or Chinese script, once with fonts that the library has to open first and once with fonts that it has used before |
| `append` | The time that `append` takes for 10,000, 100,000 and 1,000,000 characters at once, in a document that no view shows and in one on the screen |
| `first-frame` | The time from opening a window with a text of 1,000 or 100,000 characters until its first frame is ready |
| `frames-60` | The frames at 60 Hz during flings through a text, while a text grows by 500 characters a second, and during jumps to far places in a text |
| `frames-120` | The same frames at 120 Hz, on a phone that has this rate |
| `turns` | The time from the start of a turned window until its first frame is ready, with the reader in the middle of a text of 100,000 characters |

`first-frame`, `frames-60` and `frames-120` measure a `TextView` with the same text as well, for comparison. Android tells the app the times of each frame through `FrameMetrics`, and a frame counts as late when it took longer than the deadline that Android gave it. `rates` names every refresh rate that the display had during a run, because Android can change it at any time. The result of the jumps also gives the time from a jump until the last frame before the next one. The view shows the text of a far place only once a job has laid it out, and nothing else changes the window in between. The script measures the memory from outside the app with `dumpsys meminfo`, which also counts what the graphics take.

`BENCHMARK_ARGUMENTS="--es groups layout,append --ei rounds 5"` picks the groups and how often `layout`, `append`, `first-frame` and `turns` repeat a measurement, which is 10 times by default. `--ei runs` and `--ei seconds` set how often the groups of frames run each scenario and how long a run takes, 3 times and 10 seconds by default. Before each group the app waits until the phone is cool, for up to two minutes. `--ez fades true` fades in the text that streams into a `MarkdownView`. The last line of a group gives the thermal status before and after it, and whether the battery saver was on. Compare two runs only when these are the same.

CI runs the whole benchmark on emulators with Android 14 and 16 when the app or its script changes, with `--ez anyRate true`. With this option the groups of frames also run on a display that has only another refresh rate, as that of an emulator. The run shows that the benchmark works from the start to the end. Its times say nothing about a phone.

### Geometry of documents

`make document-geometry` writes where everything in a document lies, so that two versions of the layout can be compared. It runs the benchmark app on a simulator, on `SIMULATOR` or the newest iPhone, and writes one text file for each document and setting to the folder that `GEOMETRY` names. `cargo xtask compare-geometry <before> <after>` lists every row that differs, with the first words of its element, then counts them by kind and file. It fails if there are any.

```sh
make document-geometry GEOMETRY=$HOME/geometry/before
# Change the layout.
make document-geometry GEOMETRY=$HOME/geometry/after
cargo xtask compare-geometry ~/geometry/before ~/geometry/after
```

A change that should move nothing has no differences. `--tolerance 0.01` leaves out differences of at most 0.01 points. The files depend on the fonts of the iOS version, so make both on the same simulator. The repository keeps none of them.

The documents in `fixtures/short-documents` are short and written by hand, and together they hold every kind of block. They run at 320, 370 and 700 points and at three text sizes, once in a custom look with uneven paddings, and once streamed. The documents in `fixtures/documents` are long and run in four of these settings.

These are the rows of a file. Distances are in points from the top left of the element, so an element that changes its height leaves the rows below it alone.

| Row | What it holds |
| --- | --- |
| `reply` | The width and height of the document and its number of text elements |
| `step` | The height of a streamed document after each append |
| `unit` | The space above a text element, its size and its text |
| `card`, `background` | The boxes behind the elements, from the top left of the first element on them |
| `ink`, `drawing` | How far the glyphs and rectangles of an element reach, and the area that it draws in |
| `line` | The box and the baseline of a line, with the offsets of its text |
| `rectangle` | A background, rule, underline, strikethrough or list marker |
| `link`, `image`, `formula`, `formula-card` | The items of these kinds in the text |
| `card-rectangle` | A rule or underline of a formula that scrolls on a card of its own |
| `selection` | The rectangles of a selection of each line |
| `caret` | The caret before each character and after the last one |
| `glyph` | Each glyph of a line from the left, with its color and its font, and with the slant and the variation axes that the font has |

Only the files of the short documents have the last three rows. A document of more than 2,000 bytes has them only in the standard setting.

### Binary size

The size of the core in an app comes from the link map of the benchmark app's Release build for devices, which `LD_GENERATE_MAP_FILE=YES` makes Xcode write. The core links as one object, `rork_markdown.o`, so the sizes of the symbols that the map gives for that object estimate what the core adds to an app. The estimate leaves out what the linker adds for the core, such as its share of the compact unwind table, which the map gives to the linker rather than to an object. Stripping removes the symbol table but none of these bytes. Each symbol counts toward the code that reaches it through the relocations of that object, starting from the C functions. Those of `rmd_parser_`, `rmd_buffer_` and `rmd_abi_version` reach the parser, and those of `rmd_font_state_` and `rmd_display_list_` reach the layout. Math counts each symbol whose demangled path is in the math crate, the layout's `math` module or the C ABI's formula code, each instance of generic code for one of their types, and each constant or unwind entry that only those use.

In the build of 2026-12-19 the core took 2,477,459 bytes. Of those, 315,109 were reached only from the parser, 1,869,751 only from the layout, 233,607 from both and 58,992 from neither, such as exception tables and literals that the linker merges. Math took 203,413 of them.

## The C ABI

`make check-abi` proves that the C ABI delivers the text elements of a document to Swift intact. It links the Swift program in `ios/Checks/StreamChecks` with the simulator library of the core's xcframework, so the check runs the prelinked code that ships. On the simulator that `SIMULATOR` names, or on the newest iPhone simulator, the program streams each document in `fixtures/documents` and `fixtures/short-documents` through the C ABI. It reads the elements that a change names and keeps the others, as an app does. The `transcript` program of `crates/rork-markdown-benchmark` streams the same documents through the core alone, and the check fails if the two transcripts differ by a byte.

Both programs split a document into the same appends. After the finish, each program resets the document to generation 2 with the whole document and finishes it again. The transcript gives the parts that each call changed with a digest of their changed elements, and every field of every element after each finish. CI runs the check on iOS 26.5 and 27.2.

## The xcframework

`make check-link` proves that an app can link the core's xcframework next to a second Rust library, as [Packaging.md](Packaging.md) requires. The app in `ios/Checks/LinkCheck` adds the package by path, the way an app adds it by URL, and links the crate in `crates/rork-markdown-neighbor` from an xcframework of its own. That crate is a plain static library, so its copy of the Rust runtime keeps its global symbols. The check builds the app in Release for devices, for the simulator and for Mac Catalyst, and fails unless each architecture of each build holds two Rust personality routines, one for each library. A link error alone would prove nothing, because a Release link for a device or a simulator accepts two plain Rust libraries and keeps one routine for both. The check then launches the app on the simulator that `SIMULATOR` names, or on the newest iPhone simulator. The app streams a short document through the core's C ABI, sends values through an unwind in the second library, and writes `LINK-CHECK passed` to a file in its data container when every step works. The check reads that file rather than the app's output, because in a CI run on iOS 27.2 on 2026-12-13, the console that `simctl launch` relays lost what the app printed just before it quit. CI runs the check on iOS 26.5 and 27.2.

## CI on iOS

For each of iOS 26.5 and 27.2, CI runs Tests and Integration on separate GitHub-hosted runners. The Tests job builds the test bundle and the benchmark and demo apps. Integration builds the documentation and the programs for the C ABI and link checks. Both jobs look for an xcframework built with the same Xcode and inputs. On a cold cache each builds its own copy, and Tests saves it for later runs.

Run `make test CI_TESTS=1` to use the same test settings locally. CI keeps debug assertions and optimizes the Swift code so that scanning every pixel of a drawing is cheap. It runs the cases serially. In two iOS 26.5 failures on 2026-12-16, Swift Testing started hundreds of cases before Xcode processed the event that starts the run. Xcode reported a preparation timeout while tests were already running.

Each job finishes building before it boots its simulator. The runners had three virtual cores on 2026-12-15. A simulator that boots for the first time keeps those cores busy for about 15 minutes. On iOS 27.2 the load average stayed between 300 and 570, and a build of the core took 353 s right after the boot against 39 s before it. On iOS 26.5 the same build took 123 s against 25 s (2026-12-15). Each later step names the build it relies on with `make -o`, so no step builds the core again.

## The CodeQL scan

CodeQL scans the Swift code of a pull request that changes the package. On `main` and once a week it also scans the example apps and the checker in `ios/Tools/CheckSwift`. CodeQL learns about Swift code by following the compiler. After each call of `swift-frontend`, its extractor compiles the same files once more and records what they declare and call. It also records every module of the SDK that they import. The extractor exists only for Intel Macs, so it runs under Rosetta on the runners (CodeQL 2.27.7, 2026-12-30).

The scan therefore does not build with Xcode. `.github/codeql/compile_swift.py` calls `swiftc` for each target and stops after the type check, because the extractor needs no machine code. The script repeats the settings of `Package.swift` and of the two app projects. When a target gets another setting, a dependency or a file from a different folder, add it there too. If something is missing, the scan fails with the error of the compiler.

The script has this shape for these reasons (CodeQL 2.27.7, 2026-12-30).

- Every target writes a module. Without one, the extractor does not connect the calls in a target to the functions of the library, and no error says so.
- Each library and the tests compile in three parts at the same time, because a runner has three cores. The extractor tells extensions apart by their position in the target, and the macros `@Test` and `@Observable` add declarations only in the part that holds their file. Files with these macros come last, so that the positions before them are the same in every part.
- The benchmark app compiles after the tests, because it shares two files with them. CodeQL records a file only for the target that compiles it first, and the tests call the code in these files far more often.
- The checker reads swift-syntax through a text interface that the script writes before the scan starts. The scan then covers the calls into swift-syntax but not its source.
- The workflow starts the script with Python instead of the shell. The tracer replaces `/bin/bash` with a copy for Intel Macs, and the compiler below it then runs under Rosetta too.
- The workflow looks up `install_name_tool` before the scan starts. The tracer changes each program that it follows with this tool, and the first lookup took 65 s under the tracer and 3 s before it.

When you change the script, compare the calls whose target CodeQL knows, not only the files. A database can hold every file and still lack those links.

## Panics

Each export of the C ABI catches a panic inside itself and leaves a defined state behind. A panic in a call that takes a parser poisons that parser, an export never leaves an output set after a panic, and `rmd_buffer_free` and `rmd_parser_free` clear the caller's pointer before anything can panic. `make check-panics` proves this on a Release build of the FFI crate in `crates/rork-markdown-ffi`, with the core behind it. It links the crate into the Swift program in `ios/Checks/PanicChecks`, makes each export panic once, and prints one line per export with every promise the export broke.

The FFI crate's `panic-injection` feature makes an export panic while the `RMD_INJECT_PANIC` environment variable holds its name, such as `rmd_parser_append`. The program sets the variable right before one call and removes it right after. A build without the feature holds no injection code, so a size measured without it is the size an app ships.

## The math crate

The math crate's tests read three kinds of input. `tests/examples.txt` holds formulas in the format of the CommonMark spec, each with its math list, MathML, accessibility tree or spoken form, so a reviewer checks every output by eye. Each line of `tests/corpus.txt` holds one formula, and together they use every command of `symbols.txt`. The corpus tests read every prefix of each formula open, check that each command and each typed character makes its atom, and check that each operator gets the space of its class. `tests/limits.rs` checks each limit at its bound and one past it.

`make math-symbols` writes `symbol-differences.txt`, which lists every place where `symbols.txt` differs from the W3C's `unicode.xml`, Unicode's `MathClass-15.txt` and KaTeX's `symbols.ts`, at the versions that the Makefile pins. `make check-math-symbols`, which `make check-rust` runs, fails when the committed list no longer matches, so a reviewer reads each line that a change adds, as [Math.md](Math.md#commands-and-atom-classes) describes. `make check-rust` also builds the crate for `wasm32-unknown-unknown`, which the web build needs.

The MathML is proven in a browser. A change to the writer renders `tests/corpus.txt` in Chrome next to KaTeX's HTML, and its pull request shows the pages that changed.

The layout crate's `math` module is proven against WebKit, as [Math.md](Math.md#tests) describes. `tests/math.rs` lays out the formulas of `tests/math/formulas.txt` with STIX Two Math, their text with STIX Two Text and what neither has with Noto Sans Armenian, which `make math-font` downloads into `.build` and `make check-rust` downloads too, and compares them with `tests/math/webkit.txt`. After a change to the list, `make math-references` installs the pinned Playwright's WebKit with `npx`, which needs Node.js, and measures the list again. `cargo xtask math-svg` draws the layout of each formula over WebKit's glyph origins and ink as an SVG image, and a pull request that changes the layout shows the rows that changed. The same file also lays out every prefix of the math crate's corpus, and `make fuzz-math` lays out every formula that it reads.

## Fuzzing

`make fuzz` streams seeded random documents into the core parser and checks what the platform sees after every step. A seed and a case number name the same case on every machine. A document draws on these sources, and a few random edits change some bytes of it.

- Lines built from Markdown syntax, with CR and CRLF line ends, malformed UTF-8 and text outside ASCII.
- Examples from the CommonMark spec, and slices of the documents in `fixtures/documents`.
- Quotes and lists nested deeper than the 63 levels that records allow.

Each case also picks the TeX delimiters that its parser reads as math. Half the cases pick none, a quarter pick all five and the rest pick a random set. The generated lines also hold these.

- Formulas, and openers that never close.
- Prices and shell parameters.
- Runs of dollar signs.
- Partial control words.

A case cuts each document into chunks of random sizes, so a chunk may end inside a UTF-8 sequence or between a CR and an LF. Now and then the host loses a patch and catches up with a snapshot, starts a second consumer from a snapshot, resets the document to a newer generation or pushes after the finish. After each step the reference consumer has applied every patch, and its model, the parser's model and the parser's text equal those of a parser that read the text so far in one push, or in one push and a finish once the document has ended. A copy of the parser that ends the document right there must hold the model of a one-shot parse of the text so far. The layout of a document follows the parser as well, and the parts and text elements that a host keeps from its changes alone equal those of a layout that reads the whole document. The core builds the text of every element and of every table cell. The runs and the paragraphs cover each such text without dividing a character, and the markers, the quotes and the ranges of the records lie inside it. A view scrolls and draws the document at random between the steps and changes its width, while jobs lay out the rest. Now and then the document discards its lines, as an app lets it do while no view shows it. The blocks must stay one below the other, the text at the reader's place must move as far as the document says, and the end must have the places and the lines of a document that is laid out whole. The first frame after the lines were discarded must show the same lines as before. After a new width, the line that the reader reads on from must be at the same distance from the top of the visible area, and after the first width comes back, the document must be where it was. A panic fails the case too.

One document in six holds only words, runs of `*`, `_`, `~` and backticks, and the marks of links, in several scripts. The parser shows bold text, code or a link before all of its marks arrive, and takes the style or the link away if they never do, so for such a document the check also reads the text so far with comrak after each step. The finished blocks and inline content must be the ones that comrak finds.

A failing case shrinks while it keeps failing, as steps and bytes are deleted and chunks merged. The fuzzer prints the shrunk steps and writes them to `.build/fuzz`. `make fuzz` runs 1,000 cases from a seed that it takes from the clock and prints. `FUZZ_ARGUMENTS="--seed 7 --seconds 600"` repeats a seed and runs for a time instead, and `FUZZ_ARGUMENTS="--seed 7 --case 12"` runs one case again. The `fuzz` profile in `Cargo.toml` builds the parser with optimizations, debug assertions and overflow checks.

`make fuzz-math` reads seeded random TeX with the math crate. A case is one formula, inline or display, built from TeX's tokens, the crate's commands and environments, malformed commands and other scripts, and some cases repeat a part up to a limit and one past it. The crate reads the formula closed and open and a series of its prefixes open, and writes everything it writes for each one. A case fails on a panic, or when the formula read open and read closed disagree on whether it is within the limits. It takes the same `FUZZ_ARGUMENTS` and writes a failing case to `.build/fuzz`.

`make fuzz-excerpts` checks the Markdown and the HTML that the layout crate writes for selected text. A case is a document built from ordinary Markdown, with a selection that starts and ends at random characters. The Markdown of the selection is parsed again. Its blocks have the text of the selected ones, with the same formatting and in the same quotes and lists, and a panic of either writer fails the case too. Each case is written twice, the second time as a selection that goes on in another document, whose Markdown may leave out no quote, list or heading around its text. The documents hold no mark that is missing its other half, because a selection that cuts the text around such a mark can turn it into formatting. The tests in `xtask/src/fuzz/excerpt.rs` name the known cases with the Markdown that they get. It takes the same `FUZZ_ARGUMENTS` too.

The fuzzer is a generator of its own in the `xtask` crate, because the libfuzzer-sys crate builds libFuzzer from C++ sources with `cc` (libfuzzer-sys 0.4.13, 2026-12-12), and the crates take no build dependency on C. The Nightly workflow fuzzes the core for 30 minutes and the math crate and the selections for 5 each every night with the run's ID as the seed, and it uploads a failing case as an artifact. A pull request that changes the workflow runs it too.

## Miri

`make miri` runs the tests of the FFI crate under Miri, which fails a test that reads freed memory, breaks Rust's aliasing rules or leaks memory. The tests call every export the way a C host does, through raw pointers, with the `panic-injection` feature on, so the paths that catch a panic run too. Miri needs a nightly toolchain, so the Makefile pins one in `MIRI_TOOLCHAIN` and installs it with rustup on first use. `make check-rust` runs the same tests without Miri, and the Nightly workflow runs `make miri` every night.
