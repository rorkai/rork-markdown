# Packaging

An app adds the library with one line in `Package.swift`, or by its URL in Xcode, and depends on the `RorkMarkdown` product. The [README](../README.md#installation) has the line with the current version.

The core ships as a static xcframework that hides its own Rust runtime. Its build prelinks the core's Rust code with `ld -r` into one object that exports only the C API, keeps the Rust runtime local and leaves no Rust symbol undefined, and it fails when a release exports anything else. An app can then link the core next to any other Rust library without knowing it is there.

## Building the xcframework

`make xcframework` runs `ios/Sources/CRorkMarkdown/build-xcframework.sh`, which writes `.build/xcframework/CRorkMarkdown.xcframework`. `Package.swift` links it as the binary target `CRorkMarkdown`, which the `RorkMarkdown` target depends on. A checkout has no xcframework until the script runs, so run `make xcframework` before opening the package in Xcode. `make build`, `make test` and `make docs` run it first.

The script builds the FFI crate in Release for devices, and for the simulator and Mac Catalyst on arm64 and x86_64. For each of them, `ld -r` starts from the functions that `rork_markdown.h` declares, loads only the parts of the static library they need, and writes one object in which every other symbol is local. The script removes every `__LLVM` section from that object with `llvm-objcopy` from Rust's `llvm-tools` component. Some objects of the standard library that rustup ships, such as those of `compiler_builtins`, embed LLVM bitcode, and the `ld -r` of Xcode 26.6 copies it into the object whenever the core needs one of them. The `nm` of Xcode 26.6 and 27.3 cannot read bitcode from the LLVM of Rust 1.100.1 (2026-12-19). The script then fails if an `__LLVM` section remains, if the object's global symbols differ from those functions, or if it leaves a Rust symbol for another library to define. The simulator and Mac Catalyst libraries each hold both architectures, because Xcode builds both when an app builds in Release for any simulator or for Mac Catalyst (Xcode 27.2, 2026-12-12). The headers sit in a `CRorkMarkdown` folder inside each slice, so the module map cannot collide with the one of another xcframework in the same app.

Apple wants an app to declare a reason for some calls in its privacy manifest, such as `fstat`, and a library has to bring a manifest of its own for them ([Apple's documentation](https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api), read 2026-12-23). The core has no use for any of them. The standard library of Rust 1.100.1 calls `fstat` only to read the names of functions for the backtrace of a panic (2026-12-23), and none of Apple's reasons describes that. `ld -r` therefore links the `fstat` in `ios/Sources/CRorkMarkdown/fstat.rs`, which always fails. The message of a panic keeps its file and line. A backtrace has no names, so `RUST_BACKTRACE=1` prints no frames and `RUST_BACKTRACE=full` prints addresses. The script fails if a library calls one of these functions of the system again.

Rust writes the path of a source file into the library wherever its code can panic. Without remapping, the device library of 2026-12-19 held 65 paths of dependencies under the home folder of the machine that built it. The script passes `--remap-path-prefix` to the compiler, which turns the repository's root into `.` and the folder of each dependency outside it into `/cargo/deps/` followed by the folder's name. It reads those folders from `cargo metadata`, which spells them as Cargo passes them to the compiler, whether the dependencies sit in Cargo's home, a vendor folder or a Git checkout. An `=` in a folder's name becomes `_`, because the compiler splits the option at its last `=`, and the script stops when `cargo metadata` gives a path with a character that JSON escapes. The script sets the compiler flags itself, from `RUSTFLAGS` or `CARGO_ENCODED_RUSTFLAGS` and the remaps, so rustflags that configuration or the environment sets for one target do not apply. The standard library names its files under `/rustc/` and its commit. If the toolchain has the `rust-src` component of rustup, the compiler writes the path of that component's sources instead (Rust 1.100.1, 2026-12-27), so the script turns it back into the same name. Cargo's own `trim-paths` profile option does the same and is stable from Rust 1.101, as the [Cargo reference](https://doc.rust-lang.org/nightly/cargo/reference/profiles.html#trim-paths) says (read 2026-12-19), but the toolchain is pinned to 1.100.1. `ld -r` also takes `-S`, which leaves out the debug map that it would write, because the map names the object files in the build folder, which only the machine that built the library can read. The script then runs `scripts/check-build-paths.sh` on the xcframework. It removes the xcframework and fails when a file in it holds a path under `/Users` or `/home`, or one that starts with the home folder, the repository's root or Cargo's home. The check unpacks each AAR and JAR it finds, in any letter case and inside another, and reads both the archive and its files. `make check-android` runs it on the Maven repository of the Android libraries.

The release profile in `Cargo.toml` builds the FFI crate for size, at optimization level `s`. The generic code of the document layout is compiled into that crate, because only there it learns what a host keeps for each fragment. An app is about 190 KB smaller that way than with level 3. Laying out long documents takes about 1% more instructions, and what a frame that only scrolls asks the layout takes up to 7% more (iOS 27.2 simulator, 2026-12-28).

An app that adds the package by its URL never runs the script. A release therefore publishes the xcframework, and its manifest names that zip with a checksum.

## The Android library

The AAR holds the core as `librork_markdown.so`, once each for arm64, 32-bit ARM and x86-64. Gradle runs `android/scripts/build-core.sh`, which builds the crate in `crates/rork-markdown-android` in Release and links it with the Android NDK. `android/gradle/libs.versions.toml` pins the NDK and the SDK's build tools. Gradle installs missing build tools, and `make check-android` installs a missing NDK. An app that adds the AAR needs neither Rust nor the NDK.

The AAR also holds the font of formulas as an asset, which [Math.md](Math.md#the-math-font) describes. It adds 644,136 bytes to the AAR. `LICENSE` and `NOTICE` lie beside it, because the licenses of the library, of the font and of the other code in the core have to come with every copy.

The virtual machine calls `JNI_OnLoad` when it loads the library, and that function registers the others with the Kotlin object `CoreLibrary`. Nothing else is exported, so the Rust runtime of another library in the app never meets this one. R8, which shrinks and renames an app's code, must keep each registered function under its name, even one that the app never calls. The same holds for the functions of `CoreCallbacks`, which the core looks up by name while the library loads. Otherwise the library does not load. The AAR carries both rules from `consumer-rules.pro`.

The script sets the compiler flags itself, so flags from the environment do not apply. They do three things.

- They leave out the symbol tables. A build ID stays, which tells the libraries of two builds apart.
- They replace the paths of the machine that built the library, as those for the xcframework do.
- They pack the list of addresses that Android corrects when it loads the library. That saves 183 KB in a library that also holds the layout and math (2026-12-26).

The script builds at optimization level 2, one below the level of the release profile. The library for arm64 is 151 KB smaller that way. The parser benchmark and the layout tests run at most 3.4% more instructions on a Mac with Apple silicon (2026-12-27). `Cargo.toml` builds the Android crate at level `s`, as it does the FFI crate, because the generic code of the document layout is compiled into it as well. That saves another 115 KB, and the layout of a text takes less than 1% more instructions on emulators with Android 14 and 16 (2026-12-29). The script itself sets level `s` for `rork-markdown-math`, which reads the TeX of formulas, so that iOS keeps its level. That saves 21 KB more. On the same emulators, the layout of a long text with 1,500 different formulas takes about 1% more instructions, and that of a short text with formulas takes no more than before (2026-12-29).

The script also sets `LLD_VERSION`. The linker otherwise writes its own version into each library, with a path that differs between the NDK for macOS and the one for Linux, so a Mac and CI would build different files (NDK r30, 2026-12-27). Cargo does not notice a new value of this variable, so a change to it needs a clean build.

`make check-android` runs `scripts/check-android-library.sh` on the release AAR. It prints the size and the SHA-256 of each library, and fails in each of these cases.

- A library is missing, or the AAR has one for another processor.
- The assets hold no copy of `LICENSE` or `NOTICE`.
- A library exports anything beyond `JNI_OnLoad`, or needs a library of the system other than `libc`, `libdl`, `libm` and `libandroid`, which picks fonts.
- A 64-bit library has a segment that is not aligned to 16 KB. Devices with memory pages of that size cannot load it, and Google Play asks for such pages in every update from February 2027 ([Android's documentation](https://developer.android.com/guide/practices/page-sizes), read 2026-12-26).
- The library for arm64 is larger than 3.7 MB. A pull request that needs more raises the limit in the script and says why.

### The Maven artifacts

`make maven-repository` builds the library and the composable as the Maven artifacts `com.rork:rork-markdown` and `com.rork:rork-markdown-compose`. It writes them into the folder `.build/release/maven`, with `RELEASE_VERSION` as their version. No public repository has them yet. An app on the same computer can name the folder as a repository.

```kotlin
repositories {
    google()
    mavenCentral()
    maven { url = uri("/path/to/rork-markdown/.build/release/maven") }
}

dependencies {
    implementation("com.rork:rork-markdown-compose:0.1.0")
}
```

Each artifact is an AAR with a POM, its Kotlin sources and its documentation. The POM names the license, the repository and the tag of the version. `LICENSE` lies at the top of each AAR and in the `META-INF` folder of the archives with the sources and the documentation, where it does not reach the app. The app gets `LICENSE` and `NOTICE` once, from the assets of `rork-markdown`.

An app that uses the library has to compile against API level 34 or later. R8 stops when a class that the library names is missing from the SDK of the app, and the newest one that it names came with that level. The library itself compiles against a later one, which the Android Gradle Plugin would otherwise ask of every app (9.5.3, 2026-12-31). So `android/build.gradle.kts` sets `minCompileSdk`, and it has to go up with the first newer class.

In an empty app that R8 shrinks, the library adds 4.6 MB to the APK for arm64, and 2.7 MB to what a phone downloads. The core takes 3.6 MB of that and the font of formulas 0.6 MB (Android Gradle Plugin 9.5.3, 2026-12-31).

## Releasing

A release is a tag such as `0.1.0`, or `0.1.0-beta.1` for a version that `from: "0.1.0"` does not pick up. `scripts/tag-release.sh` replaces the path of the binary target in `Package.swift` with the URL and the checksum of the zip, and writes the version into the line that installs the library in the README. It commits both changes on top of the released commit and tags it. Only the tag holds the commit. If it were on `main`, a later checkout of `main` would link an old core under newer Swift code. The README on `main` gets the version with a pull request after the release.

To release, start the Release workflow from `main` with the version. It stops if the version has another form, if CI has not passed on the commit or if the tag exists. It then builds the xcframework without a cache, checks `NOTICE` and runs `scripts/check-release.sh` with Xcode 26.6 and 27.2. The next job uploads the zip to a draft release, pushes the tag and publishes the draft. Its notes are the pull requests that GitHub lists since the previous release, and the job stops if there are none. Only this job may write to the repository. It runs in the `release` environment, where the repository's settings can ask for an approval first.

`make check-release` tries a release without publishing anything. It tags `RELEASE_VERSION` in a copy of the repository and builds the empty app in `ios/Checks/ReleaseCheck`, which depends on exactly that version by the package's URL. A SwiftPM mirror sends the URL to the copy, and the zip already lies in the download cache. Both belong to a home folder in `.build/release/check`, so the check leaves your own SwiftPM caches and settings alone. The app has to build for a device and for the simulator, find `LICENSE` and `NOTICE` in the package and in the xcframework, and show a formula on the simulator that `SIMULATOR` names. A pull request that changes `Package.swift`, the scripts or the app runs the same check in CI.

Once a release is published, its run builds the documentation for iOS and Android from the same commit and publishes it on GitHub Pages. The run passes even if that fails, because the release is already out. To publish the documentation by hand, start the Documentation workflow from `main`. The site then describes `main`, which can be ahead of the newest release, until the next release replaces it. `make docs-site` builds the same site on your Mac.

### When a release fails

- If no tag was pushed, start the workflow again. It deletes a draft that the failed run left behind and makes a new one. If somebody made a draft of the version by hand, the run stops instead.
- If the tag was pushed but the draft was not published, run the failed job of the same run again. It publishes the draft that is there, once the zip matches the checksum in the tag's manifest. A new run stops, because the tag exists.
- If that draft is gone, release the next version. An app may have resolved the tag already, so a tag never moves.

## Why

Every Rust static library carries its own copy of the Rust standard library and runtime, and their symbols are global. Two such libraries in one app either fail to link with duplicate symbols or quietly share one copy of the runtime, so a panic in one library unwinds through code from the other. Xcode links a Release build for a device or a simulator with `-dead_strip`, and two plain Rust libraries then link without an error and keep one personality routine for both. A Mac Catalyst build fails with duplicate symbols instead (Xcode 27.2, 2026-12-12). Prelinking keeps each copy private. In the measurements behind this choice, prelinking rork-stream as well as the core added 16 KB to the app. [#16](https://github.com/rorkai/rork-markdown/pull/16) holds those measurements, from Release builds of a stub core next to rork-stream 0.4.0 on an iPhone 17 Pro (2026-12-11).
