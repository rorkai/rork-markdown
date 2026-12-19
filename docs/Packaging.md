# Packaging

An app adds the library with one line in `Package.swift`, or by its URL in Xcode, and depends on the `RorkMarkdown` product. No version is released yet.

```swift
.package(url: "https://github.com/rorkai/rork-markdown", from: "0.1.0"),
```

The core ships as a static xcframework that hides its own Rust runtime. Its build prelinks the core's Rust code with `ld -r` into one object that exports only the C API, keeps the Rust runtime local and leaves no Rust symbol undefined, and it fails when a release exports anything else. An app can then link the core next to any other Rust library without knowing it is there.

## Building the xcframework

`make xcframework` runs `ios/CRorkMarkdown/build-xcframework.sh`, which writes `.build/xcframework/CRorkMarkdown.xcframework`. `Package.swift` links it as the binary target `CRorkMarkdown`, which the `RorkMarkdown` target depends on. A checkout has no xcframework until the script runs, so run `make xcframework` before opening the package in Xcode. `make build`, `make test` and `make docs` run it first.

The script builds the FFI crate in Release for devices, and for the simulator and Mac Catalyst on arm64 and x86_64. For each of them, `ld -r` starts from the functions that `rork_markdown.h` declares, loads only the parts of the static library they need, and writes one object in which every other symbol is local. The script removes every `__LLVM` section from that object with `llvm-objcopy` from Rust's `llvm-tools` component. Some objects of the standard library that rustup ships, such as those of `compiler_builtins`, embed LLVM bitcode, and the `ld -r` of Xcode 26.6 copies it into the object whenever the core needs one of them. The `nm` of Xcode 26.6 and 27.3 cannot read bitcode from the LLVM of Rust 1.100.1 (2026-12-19). The script then fails if an `__LLVM` section remains, if the object's global symbols differ from those functions, or if it leaves a Rust symbol for another library to define. The simulator and Mac Catalyst libraries each hold both architectures, because Xcode builds both when an app builds in Release for any simulator or for Mac Catalyst (Xcode 27.2, 2026-12-12). The headers sit in a `CRorkMarkdown` folder inside each slice, so the module map cannot collide with the one of another xcframework in the same app.

An app that adds the package by its URL never runs the script, so a release has to publish the xcframework and point the binary target at it with a checksum. No release does that yet.

## Why

Every Rust static library carries its own copy of the Rust standard library and runtime, and their symbols are global. Two such libraries in one app either fail to link with duplicate symbols or quietly share one copy of the runtime, so a panic in one library unwinds through code from the other. Xcode links a Release build for a device or a simulator with `-dead_strip`, and two plain Rust libraries then link without an error and keep one personality routine for both. A Mac Catalyst build fails with duplicate symbols instead (Xcode 27.2, 2026-12-12). Prelinking keeps each copy private. In the measurements behind this choice, prelinking rork-stream as well as the core added 16 KB to the app. [#16](https://github.com/rorkai/rork-markdown/pull/16) holds those measurements, from Release builds of a stub core next to rork-stream 0.4.0 on an iPhone 17 Pro (2026-12-11).
