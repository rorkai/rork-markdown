<div align="center">

# rork-markdown

<p><strong>Native Markdown rendering for streaming text on iOS and Android.</strong><br>
For chat apps that show replies a few characters at a time.</p>

[![CI](https://img.shields.io/github/actions/workflow/status/rorkai/rork-markdown/ci.yml?branch=main&label=CI&style=flat)](https://github.com/rorkai/rork-markdown/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat)](LICENSE)
[![iOS](https://img.shields.io/badge/iOS-26%2B-000000?style=flat)](#requirements)
[![Swift](https://img.shields.io/badge/Swift-6-F05138?style=flat)](Package.swift)
[![Rust](https://img.shields.io/badge/core-Rust-B7410E?style=flat)](#architecture)

[Overview](#overview) · [Status](#status) · [Installation](#installation) · [Usage](#usage) · [Goals](#what-its-built-for) · [Architecture](#architecture) · [How it works](#how-it-works) · [Contributing](#contributing)

</div>

## Overview

Chat apps show an AI reply a few characters at a time. Rendering that text as native Markdown while it arrives is hard. Syntax arrives half-written, and text the reader has already seen must not jump as more lands. Code blocks can run to thousands of lines, and math has to be typeset.

rork-markdown parses the text in one Rust core that reads each new piece as it arrives. Each platform then updates only the blocks that changed. On iOS, the core also lays out most of the text, and TextKit 2 lays out the rest, such as code. On Android, the platform's own views do.

## Status

The library is in early development, and nothing is released yet. The first step checks that the design holds up on real devices. Android support is planned.

## Installation

Add the package in `Package.swift`, or by its URL in Xcode, and depend on the `RorkMarkdown` product. The line resolves once 0.1.0 is released.

```swift
.package(url: "https://github.com/rorkai/rork-markdown", from: "0.1.0"),
```

## Usage

Show a reply with the `Markdown` view. Pass the whole text each time it grows, and set `isComplete` once it stops.

```swift
import RorkMarkdown
import SwiftUI

struct ReplyView: View {
    let text: String
    let isWriting: Bool

    var body: some View {
        ScrollView {
            Markdown(text, isComplete: !isWriting)
                .padding()
        }
    }
}
```

The view takes its font and line height from the environment and follows Dynamic Type. Code blocks at the top level show their language and a copy button, and their long lines scroll sideways, as wide tables do. An app can style headings, code blocks and tables, and it can set the attributes of inline text and the spacing between blocks. A code highlighter colors code blocks by their syntax as their lines arrive. An app can also draw a code block with a view of its own, such as a chart of the data the block holds. The demo app in `ios/Demo` shows each of them, and `make demo` opens it on a simulator. The parser reads block structure and the inline syntax of CommonMark. From GitHub Flavored Markdown it also reads tables and task list items, and strikethrough and links for bare URLs and email addresses. The view loads no image by itself. An app that gives it an image renderer shows each image in a view of its own, in a box whose size the app chooses before the image loads, so the text does not move when it arrives. Without a renderer, and in a table cell, an image shows its alternative text. Selected text copies as plain text and as HTML, so a table pastes as a table into an app that pastes formatted text.

TeX math is typeset in place, between `$…$` or `\(…\)` in a line, between `$$…$$` or `\[…\]` on lines of its own, and in fenced code blocks whose info string is `math`. A price such as `$5` stays text. `markdownMathDelimiters(_:)` picks the delimiters that count, and an empty set turns math off. A formula copies as its TeX source, and VoiceOver reads it in words, or as its source in a table cell for now. [Math.md](docs/Math.md) lists the commands that typeset.

## What it's built for

These are the goals the design works toward. None of them ships yet.

- **Streaming first.** An update changes only the blocks that the new text touches, so its cost grows with the update, not with the document.
- **A steady page.** Text the reader has already seen stays where it is while new text arrives.
- **Native text.** Text keeps the platform's selection, Dynamic Type and accessibility.
- **Long code blocks.** A code block of thousands of lines scrolls without stalling the main thread.
- **Math.** TeX math is typeset in place, next to the text around it.
- **One core.** iOS and Android share the parser, so a document reads the same on both.

## Architecture

```mermaid
flowchart LR
  subgraph CORE["Rust core"]
    PARSER["Parser"]
    STATE["Streaming state"]
    MATH["TeX math"]
  end
  ABI["C ABI<br/>hands out patches"]
  IOS["Swift package<br/>iOS"]
  ANDROID["Kotlin layer<br/>Android, planned"]
  CORE --> ABI
  ABI --> IOS
  ABI -.-> ANDROID
```

## How it works

The app hands the core each new piece of text, so the core only ever receives appends. In return it hands out patches. A patch inserts or removes a block, or replaces or updates one in place, and gives its positions as UTF-16 offsets, the unit TextKit uses.

An append can end in the middle of syntax, such as the opening `**` of bold text or a link without its target. The core holds those markers back briefly while later text shows what they are, so raw syntax rarely flashes on screen before it becomes formatting.

The core has hard limits on the input it parses. A document past one of them shows as plain text instead of stalling the app.

## Requirements

- iOS 26 or later
- Xcode 26 or later

The package builds for Mac Catalyst, but nothing tests it there yet.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you open an issue or a pull request.

## Security

Report a security problem privately, as [SECURITY.md](SECURITY.md) explains.

## License

rork-markdown is available under the Apache License 2.0. See [LICENSE](LICENSE) for the full text. The core includes Unicode and HTML data, and its C library compiles in the Rust standard library and crates such as HarfRust and ICU4X. Each comes under its own license, which [NOTICE](NOTICE) gives, and `make xcframework` copies `NOTICE` into the XCFramework. An app that ships the library reproduces `NOTICE`, for example on an acknowledgments screen.
