# iOS

This folder holds the Swift package, two apps and the programs that check the package. `Package.swift` lies at the root of the repository, because Swift Package Manager installs a package by URL only from there. Run each command from the root too.

| Folder | What it holds | Command |
| --- | --- | --- |
| `Sources/RorkMarkdown` | The library that an app imports, and its documentation. | `make build`, `make docs` |
| `Sources/RorkMarkdownScrollView` | A scroll view for many documents with one selection, which apps cannot use yet. | `make build`, `make docs` |
| `Sources/CRorkMarkdown` | The C module of the Rust core, and the script that builds the core for it. | `make xcframework` |
| `Tests/RorkMarkdownTests` | The tests of both libraries. | `make test` |
| `Demo` | An app that shows the view in a chat. | `make demo` |
| `Benchmark` | An app that streams and scrolls long documents and measures them. | `make benchmark` |
| `Checks/HeaderImport` | A file that uses the functions of the C header from Swift. | `make check-header-import` |
| `Checks/LinkCheck` | An app that links the core next to a second Rust library. | `make check-link` |
| `Checks/PanicChecks` | A program that makes each function of the C API panic once, and looks at what it leaves behind. | `make check-panics` |
| `Checks/StreamChecks` | A program that proves that Swift gets the same elements from the core as Rust. | `make check-abi` |
| `Checks/ReleaseCheck` | An empty app for each product, which adds the package by its URL. The check prepares a release for it on your Mac. | `make check-release` |
| `Tools/CheckSwift` | The rules for comments and documentation in Swift files. | `make lint`, `make test-check-swift` |

`RorkMarkdown.xcworkspace` opens the package and both apps in Xcode. Run `make xcframework` before you open it for the first time.

[CONTRIBUTING.md](../CONTRIBUTING.md) lists the other commands, and [Testing.md](../docs/Testing.md#benchmarks) describes `make benchmark` with its arguments. [Testing.md](../docs/Testing.md) and [Packaging.md](../docs/Packaging.md) explain what the checks prove, and [Engineering.md](../docs/Engineering.md) explains how the Swift code and the core fit together.
