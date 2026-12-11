# Packaging

The core ships to iOS as a static xcframework. Its Rust code is prelinked into one object that exports only the C ABI, and an app links rork-stream's published library next to it unchanged. This page records why, from Release builds of the stub core in `crates/rork-markdown-stub` with rork-stream 0.4.0 (2026-12-11). `ios/Packaging` builds every app and runs every check named here, as its README describes.

## The options

Rust links its standard library and runtime into every static library it builds, so an app that links two Rust libraries carries two copies of them. Each option keeps the copies apart in a different way.

Option A builds each library as a static xcframework, and `ld -r` prelinks its Rust code into one object that exports only its C API. One variant prelinks only the core, and the other prelinks rork-stream as well. Option C builds each library as a dynamic framework.

Option B builds both crates into one static library. Cargo gives that build one panic strategy, and rork-stream 0.4.0 needs abort, so the design rules B out. Building it also compiles C through rork-stream's dependencies, which [Engineering](Engineering.md) bans, so B has no app in this repository.

## Results

Sizes come from the stripped device build and count the executables of embedded frameworks. They are measured against an app that links only rork-stream. Every other row comes from an iPhone 17 Pro on iOS 27.0.1.

| | A, core prelinked | A, both prelinked | C |
|---|---:|---:|---:|
| Added to the executable | 265 KB | 281 KB | 405 KB |
| Added to the zipped app | 126 KB | 142 KB | 156 KB |
| Launch, p50 of 20 | 57.0 ms | 53.5 ms | 55.6 ms |
| Bare call, p50 | 0.67 ns | 0.83 ns | 0.92 ns |
| Empty append, p50 | 2.29 ns | 2.79 ns | 2.12 ns |
| Exports that meet contract 6 after a panic | 11 of 11 | 11 of 11 | 11 of 11 |
| Panic, session and stream runs that pass | 4 of 4 | 4 of 4 | 4 of 4 |

The size gate allows 800 KB in the executable and 400 KB zipped, so every option passes with room. B, built once outside the repository, added 380 KB and 192 KB.

Launch time does not separate the options. Over 20 rounds that alternate the order of the apps, the app with only rork-stream launched in 54.8 ms at p50 and an empty app in 48.4 ms. The three options sit within 3.5 ms of each other, while single launches of one app spread over 20 ms. Each app launches once before the timed rounds and nothing reboots between launches, so these are warm launches in Apple's terms.

In each run of the sequence, the app makes the core panic, checks that the parser is poisoned and that a new parser works, then creates a rork-stream session and streams 150 of 150 frames from the test sender at 27.5 to 29 fps. Those runs used a later build of the same apps, whose gate first waits for local network access, because the first build exited before iOS could ask for it. The sizes and times come from the build before that change.

In both variants of A, `check-symbols.sh` reads `nm` and the link map. Each prelinked object exports only its C API, keeps its Rust runtime symbols local and leaves no Rust symbol undefined, and each library supplies its own `_rust_eh_personality`.

## Why A with only the core prelinked

It adds the least to the app and leaves rork-stream's library exactly as published. Prelinking rork-stream as well saves nothing and costs an exception that would follow every rork-stream release. After `ld -r`, rork-stream's Swift CryptoKit bridge makes the app link fail an ld assertion, so that variant has to keep the bridge's object outside the prelink. C adds 140 KB more to the executable and a framework load at launch, for no gain that the measurements show.

## Unwind and abort

Contract 6 has every export catch a panic and return, which needs the release profile to unwind. With abort, the first panic ends the app, so the core builds with unwind. The comparison below shows that unwind costs no measurable time. The median of five runs' p50 differs by at most 0.4 ns in either direction, and abort saves about 5 KB of code.

| App | Bare call, unwind | Bare call, abort | Empty append, unwind | Empty append, abort |
|---|---:|---:|---:|---:|
| A, core prelinked | 0.67 ns | 0.67 ns | 2.29 ns | 2.58 ns |
| A, both prelinked | 0.83 ns | 0.62 ns | 2.79 ns | 2.42 ns |
| C | 0.92 ns | 0.96 ns | 2.12 ns | 2.29 ns |
