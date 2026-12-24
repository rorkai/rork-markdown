<div align="center">

# rork-markdown

<p><strong>Streaming Markdown on one Rust core.</strong></p>

Renders text, tables, code and math as they arrive. Runs on iOS today. Android, web and desktop are planned.

[![CI](https://img.shields.io/github/actions/workflow/status/rorkai/rork-markdown/ci.yml?branch=main&label=CI&style=flat)](https://github.com/rorkai/rork-markdown/actions/workflows/ci.yml)
[![iOS](https://img.shields.io/badge/iOS-26%2B-000000?style=flat)](#installation)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat)](LICENSE)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/3bab4cc9-eb2d-4729-881c-c2972fad8537">
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="https://github.com/user-attachments/assets/39277d0b-0b75-476e-b4cb-71b68219651c">
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/99aa16dd-0a74-4da8-ae20-c5b07a753314">
  <source media="(prefers-reduced-motion: reduce)" srcset="https://github.com/user-attachments/assets/92ce3f06-2ac6-4f55-9db6-8da2583e2698">
  <source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/4a9fb4af-75f9-427d-a68d-bfb58d5a0df6">
  <source media="(max-width: 600px)" srcset="https://github.com/user-attachments/assets/63382119-f6de-4384-9d60-f146962f5956">
  <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/2ffa2711-7125-4ade-b356-9352b0ca8bb9">
  <img src="https://github.com/user-attachments/assets/393ffbd4-d905-489b-90cd-432d7186e4a3" width="838" alt="Markdown arrives a few characters at a time, and beside it a phone shows them as text, a formula, a table and a code block.">
</picture>

</div>

## What it does

- **Streaming built in.** Pass the whole text each time it grows. The view lays out only the blocks that change, and bold text, code and display formulas usually look right before their closing marks arrive.
- **120 Hz scrolling.** On an iPhone 17 Pro, a chat of 30 messages with formulas and wide tables scrolls [without a dropped frame](docs/Math.md#budgets).
- **One selection.** It runs through text, lists and tables, and it copies as formatted text.
- **GitHub Flavored Markdown.** Tables, task lists, strikethrough and bare links work on top of CommonMark.
- **Its own text engine.** The Rust core parses the text, breaks the lines and typesets the math, and the platform draws the result. On iOS, TextKit still lays out what the core does not support yet, such as code blocks.
- **Native text.** Dynamic Type, dark mode, VoiceOver and right-to-left text work without any setup.

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/34630663-3e79-4b14-8faa-62f3c6a6f1d7">
        <img src="https://github.com/user-attachments/assets/c38ec84d-ea12-4f6f-8739-cb95930e46c8" alt="A formula for the spread of readings, between two lines of text with formulas in them.">
      </picture>
      <p>TeX in a line of text and on its own</p>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/afa99cf4-ff75-47e6-8c4a-f7a4e9dfc66f">
        <img src="https://github.com/user-attachments/assets/8b557158-0a2d-4407-afac-f215ee2604ff" alt="A table of rain gauges with a link, bold text and formulas in its cells.">
      </picture>
      <p>Links and formulas in the cells of a table</p>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/30858850-3104-4ac7-8e74-3672b3dfd6ce">
        <img src="https://github.com/user-attachments/assets/c1c58095-47c8-4ed2-8c62-57237dec6a72" alt="A Swift function in color, below the name of its language and a copy button.">
      </picture>
      <p>Code in the colors of your highlighter</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/bb2129c7-f719-4be7-9837-263417a40ab6">
        <img src="https://github.com/user-attachments/assets/7a7dde04-5b83-4f29-8aaf-0238f6ecfb5e" alt="A selection with its two handles, which runs from a paragraph through a list into a table.">
      </picture>
      <p>A selection from a paragraph into a table</p>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/e1dc4573-3cac-4392-998b-9aa1589d039d">
        <img src="https://github.com/user-attachments/assets/30834715-d64b-4c0d-980c-2cd51b68ada9" alt="A reply with indigo headings, teal bullets and an orange line beside a quote.">
      </picture>
      <p>Your own fonts, colors and bullets</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/3ec75017-212f-484e-8c8b-97209b582dc5">
        <img src="https://github.com/user-attachments/assets/1f3ce964-77f5-4270-9086-411108038646" alt="An Arabic reply whose heading, list and quote start on the right.">
      </picture>
      <p>Arabic text, with its bullets on the right</p>
    </td>
  </tr>
</table>

The [overview](ios/RorkMarkdown/RorkMarkdown.docc/RorkMarkdown.md) lists everything that the view shows and what it leaves out, and [Showing Math](ios/RorkMarkdown/RorkMarkdown.docc/ShowingMath.md) lists the TeX commands. `make demo` opens the demo app on a simulator.

## Installation

You need iOS 26 and Xcode 26 or later. Add the package in `Package.swift`, or by its URL in Xcode, and depend on the `RorkMarkdown` product.

```swift
.package(url: "https://github.com/rorkai/rork-markdown", from: "0.1.0"),
```

The line resolves once 0.1.0 is released. Until then, [set up a clone](CONTRIBUTING.md#set-up), run `make xcframework` in it and add its folder to your app as a local package.

## Usage

```swift
Markdown(text, isComplete: isComplete)
```

`Markdown` is a SwiftUI view. Pass it the whole text so far, and set `isComplete` once the text stops growing. For a document that is already whole, `Markdown(text)` is enough. In a `ScrollView`, a reader at the end follows the text as it grows.

The usual source is the reply of a language model. [StreamingReply.swift](ios/Demo/Demo/StreamingReply.swift) in the demo app collects one from a stream.

## How it works

Text passes through three layers. The parser keeps it as blocks and reports the ones that a new piece changed. The layout turns their paragraphs into glyphs and lines at exact positions. The platform draws them, and it answers selection and VoiceOver from the same positions. The first two layers are the Rust core, so another platform can reuse them. Only iOS has the third one today.

[Engineering.md](docs/Engineering.md) describes the design and its rules, and [CONTRIBUTING.md](CONTRIBUTING.md) helps you to make a change. Report a security problem as [SECURITY.md](SECURITY.md) explains.

## License

rork-markdown is available under the [Apache License 2.0](LICENSE). It includes code and data under other licenses, so an app that ships it reproduces [NOTICE](NOTICE), for example on an acknowledgments screen.
