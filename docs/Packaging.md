# Packaging

An app adds the library with one line in `Package.swift`, or by its URL in Xcode, and depends on the `RorkMarkdown` product. No version is released yet.

```swift
.package(url: "https://github.com/rorkai/rork-markdown", from: "0.1.0"),
```

The core ships as a static xcframework that hides its own Rust runtime. Its build prelinks the core's Rust code with `ld -r` into one object that exports only the C API, keeps the Rust runtime local and leaves no Rust symbol undefined, and it fails when a release exports anything else. An app can then link the core next to any other Rust library without knowing it is there.

## Why

Every Rust static library carries its own copy of the Rust standard library and runtime, and their symbols are global. Two such libraries in one app either fail to link with duplicate symbols or quietly share one copy of the runtime, so a panic in one library unwinds through code from the other. Prelinking keeps each copy private. In the measurements behind this choice, prelinking rork-stream as well as the core added 16 KB to the app. [#16](https://github.com/rorkai/rork-markdown/pull/16) holds those measurements, from Release builds of a stub core next to rork-stream 0.4.0 on an iPhone 17 Pro (2026-12-11).
