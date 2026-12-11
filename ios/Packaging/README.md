# Packaging experiments

These apps and scripts measure how an app can link the core next to rork-stream 0.4.0. Each option packages the stub core from `crates/rork-markdown-stub` with the stream library, and the scripts check the symbols, run the panic, session and stream sequence, and measure size and launch time.

| App | What it links |
|---|---|
| `Empty` | Nothing, to show what a bare SwiftUI app costs. |
| `StreamOnly` | rork-stream 0.4.0 from its release URL, the baseline every option is measured against. |
| `PrelinkedCore` | Option A with only the core prelinked, next to the release's rork-stream. |
| `PrelinkedBoth` | Option A with both libraries prelinked. |
| `Dynamic` | Option C, each library as a dynamic framework. |

Prelinking runs `ld -r` over a library's own object and its archive with a list of the C functions to export. Only the archive members that object needs come in, and every other symbol, including the Rust runtime, becomes local. Two prelinked libraries can then carry their own copies of the Rust standard library without a duplicate symbol. An archive member with Objective-C or Swift sections, such as rork-stream's CryptoKit bridge, stays outside `ld -r`, because the app link fails an ld assertion on its class data after `ld -r`. That member keeps its global symbols, which carry the bridge's hashed prefix.

Option B, one Rust staticlib built from both crates, has no app here. Cargo gives such a build one panic strategy, and rork-stream 0.4.0 expects a panic on its worker thread to abort the app, so B is only safe once rork-stream catches that panic itself. Building it also compiles rork-stream's C dependencies, which the repository's rules forbid.

## Running

The scripts need Xcode, rustup with the pinned toolchain and the iOS targets, `mise` for Tuist, and `ffmpeg` for the test video.

```sh
scripts/fetch-rork-stream.sh
scripts/build-frameworks.sh plain
scripts/build-apps.sh plain iphoneos
scripts/check-symbols.sh plain
scripts/measure-size.sh plain
```

`build-frameworks.sh` takes `plain`, `injection` or `abort`. The `injection` build adds the stub's `panic-injection` feature for the panic checks, and `abort` builds the core with `panic = "abort"` to compare its size and speed with unwinding. Sizes come from `plain`, the build an app would ship.

`build-apps.sh` builds for `iphoneos` without signing unless `DEVELOPMENT_TEAM` is set. Set it, and `TUIST_BUNDLE_PREFIX` to a prefix your team can sign, before building for a device.

The gate sequence streams from rork-stream's test sender, built from the source that `fetch-rork-stream.sh` checks out.

```sh
cd ../../.build/packaging/rork-stream/source
scripts/make-test-video.sh
cargo run --release -p test-sender -- --fps 30 build/sample-30fps.h264
```

The sender's build compiles a Swift bridge with the `swiftc` it finds first on `PATH`, which has to be Xcode's. A simulator reaches it at `http://127.0.0.1:8080/offer`. For a device, start it with `--listen 0.0.0.0:8080 --ip` and the Mac's address on the network the device shares, and pass that URL to the runner. On a device, a gate run first waits up to 60 seconds for local network access, so someone at the phone can tap Allow the first time each app asks.

```sh
scripts/build-frameworks.sh injection
scripts/build-apps.sh injection iphonesimulator
scripts/run-gates.sh injection simulator <udid> gate http://127.0.0.1:8080/offer
scripts/run-gates.sh injection simulator <udid> panics
scripts/build-apps.sh plain iphonesimulator
scripts/measure-launch.sh plain simulator <udid> 20
scripts/build-frameworks.sh abort
scripts/build-apps.sh abort iphonesimulator
scripts/compare-panic-strategies.sh simulator <udid> 5
```

`run-gates.sh` installs the apps and runs each one in a mode. In `gate` mode an app makes `rmd_append` panic, checks that the parser is poisoned and that a new parser works, then creates a rork-stream session and receives 150 frames from the sender. `panics` runs the checks from `ios/PanicChecks` inside the app, and `bench` times the bare call and the empty append in batches of 1,000 calls. `measure-launch.sh` launches each app once to warm it up, then times each launch from process start to the first display refresh after the app's first view enters its window, alternating the order of the apps between rounds. `compare-panic-strategies.sh` alternates the unwind and abort builds five times and reports the median of each run's p50. The scripts print one line per run and write everything they build and measure under `.build/packaging` at the repository root.

`measure-size.sh` strips each executable the way an archive does and adds the executables of embedded frameworks, so moving code into a framework does not make an app look smaller. It reports each app against `StreamOnly`, as the stripped executables and as a zip of the app.
