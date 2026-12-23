<div align="center">

# rork-markdown

<p><strong>Native Markdown rendering for streaming text on iOS.</strong><br>
For chat apps that show replies a few characters at a time.</p>

[![CI](https://img.shields.io/github/actions/workflow/status/rorkai/rork-markdown/ci.yml?branch=main&label=CI&style=flat)](https://github.com/rorkai/rork-markdown/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat)](LICENSE)
[![iOS](https://img.shields.io/badge/iOS-26%2B-000000?style=flat)](#requirements)
[![Swift](https://img.shields.io/badge/Swift-6-F05138?style=flat)](Package.swift)
[![Rust](https://img.shields.io/badge/core-Rust-B7410E?style=flat)](#architecture)

[Overview](#overview) · [Status](#status) · [Installation](#installation) · [Usage](#usage) · [Goals](#what-its-built-for) · [Architecture](#architecture) · [How it works](#how-it-works) · [Contributing](#contributing)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/73594d93-4897-4f47-924d-fa56bff8c852">
  <img src="https://github.com/user-attachments/assets/4becba4e-f5a3-43da-ac5f-be220d3a33c6" width="380" alt="A question about a pendulum and its reply, with a formula, a table, a code block with a copy button and a numbered list.">
</picture>

</div>

## Overview

Chat apps show an AI reply a few characters at a time. Rendering that text as native Markdown while it arrives is hard. Syntax arrives half-written, and text the reader has already seen must not jump as more lands. Code blocks can run to thousands of lines, and math has to be typeset.

rork-markdown parses the text in one Rust core that reads each new piece as it arrives. The app then updates only the blocks that changed. The core also typesets math and lays out most of the text, and TextKit 2 lays out the rest, such as code.

## Status

The library is in early development, and nothing is released yet. It renders replies on iPhone and iPad today. Android support is planned.

## Installation

Add the package in `Package.swift`, or by its URL in Xcode, and depend on the `RorkMarkdown` product.

```swift
.package(url: "https://github.com/rorkai/rork-markdown", from: "0.1.0"),
```

The line resolves once 0.1.0 is released. Until then, clone the repository, set it up as [CONTRIBUTING.md](CONTRIBUTING.md#set-up) describes, run `make xcframework` and add the folder to your app as a local package.

## Usage

Show a reply with the `Markdown` view. Pass the whole text each time it grows, and set `isComplete` once it stops. In this example, a model collects the pieces of the reply as they arrive, and the view shows them. The code is [a file of the demo app](ios/Demo/Demo/StreamingReply.swift).

```swift
import RorkMarkdown
import SwiftUI

/// A reply that collects the pieces of text as they arrive.
@MainActor
@Observable
final class StreamingReply {
    private(set) var text = ""
    private(set) var isComplete = false

    func receive(_ pieces: some AsyncSequence<String, any Error>) async throws {
        defer {
            isComplete = true
        }
        for try await piece in pieces {
            text += piece
        }
    }
}

struct StreamingReplyView: View {
    let pieces: AsyncThrowingStream<String, any Error>
    @State private var reply = StreamingReply()

    var body: some View {
        ScrollView {
            Markdown(reply.text, isComplete: reply.isComplete)
                .padding()
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .task {
            try? await reply.receive(pieces)
        }
    }
}
```

- The view shows CommonMark with the tables, task lists and strikethrough of GitHub Flavored Markdown, and it typesets [the math of TeX](ios/RorkMarkdown/RorkMarkdown.docc/ShowingMath.md).
- Code blocks have the name of their language and a copy button, and a highlighter that you write colors the code.
- The reader can select and copy the text, open or share a link from its menu, and listen to the reply with VoiceOver.
- Styles change the look of each kind of block, and your own views can draw images and code blocks.
- The text that the reader sees stays in place while a reply grows.

The [overview of the documentation](ios/RorkMarkdown/RorkMarkdown.docc/RorkMarkdown.md) lists everything that the view shows and what it leaves out, and names the API for each. To read it with all of its links, add the package and choose Product › Build Documentation in Xcode. `make demo` opens the demo app on a simulator.

## What it's built for

The design works toward these goals.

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
    LAYOUT["Text layout"]
  end
  ABI["C ABI<br/>hands out patches<br/>and display lists"]
  IOS["Swift package<br/>iOS"]
  ANDROID["Kotlin layer<br/>Android, planned"]
  CORE --> ABI
  ABI --> IOS
  ABI -.-> ANDROID
```

## How it works

The app hands the core each new piece of text, so the core only ever receives appends. In return it hands out patches. A patch inserts or removes a block, or replaces or updates one in place, and gives its positions as UTF-16 offsets, the unit TextKit uses.

An append can end in the middle of syntax, such as the opening `**` of bold text or a link without its target. The core holds those markers back briefly while later text shows what they are, so raw syntax rarely flashes on screen before it becomes formatting.

The app applies the patches to the reply that it shows and gives the core the text and the fonts of each paragraph that changed. The core breaks the lines, places the glyphs and returns a display list, which the app draws. Formulas go through the core in the same way.

The core has hard limits on its input, so that no reply can stall the app. Once a reply nests more than 61 quotes or 30 lists in one another, the rest of it shows as plain text.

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
