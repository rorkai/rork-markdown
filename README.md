<div align="center">

# rork-markdown

<p><strong>Streaming Markdown on one Rust core.</strong></p>

Renders text, tables, code and math as they arrive. Runs on iOS today. Android, web and desktop are planned.

[![CI](https://img.shields.io/github/actions/workflow/status/rorkai/rork-markdown/ci.yml?branch=main&label=CI&style=flat)](https://github.com/rorkai/rork-markdown/actions/workflows/ci.yml)
[![iOS](https://img.shields.io/badge/iOS-26%2B-000000?style=flat)](#installation)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat)](LICENSE)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/05c59c96-354f-4278-aad2-ccf835cca1fa">
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="https://github.com/user-attachments/assets/d140985e-3339-476e-8f13-89384b505ebd">
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/6cf079cf-b72f-491d-b135-25c574be7206">
  <source media="(prefers-reduced-motion: reduce)" srcset="https://github.com/user-attachments/assets/a0a9d0a9-3699-4415-ae25-5d80771a2e28">
  <source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/9942cebb-41ca-4de3-9a0a-812a64b2ebd9">
  <source media="(max-width: 600px)" srcset="https://github.com/user-attachments/assets/b6c9c62f-0616-48e7-a570-eaafb4095687">
  <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/85f73e9b-df4b-4e63-b5f1-69b50a44bc30">
  <img src="https://github.com/user-attachments/assets/f82adf47-d141-41db-9980-22cd9ee3a532" width="838" alt="Markdown arrives a few characters at a time, and beside it a phone shows them as text, a formula, a table and a code block.">
</picture>

</div>

## What it does

- **Streaming built in.** Pass the whole text each time it grows. The view lays out only the blocks that change, and bold text, code and display formulas look right before their closing marks arrive.
- **120 Hz scrolling.** On an iPhone 17 Pro, a chat of 30 messages with formulas and wide tables scrolls [without a dropped frame](docs/Math.md#budgets).
- **One selection.** It runs through text, lists and tables, and it copies as formatted text.
- **GitHub Flavored Markdown.** Tables, task lists, strikethrough and bare links work on top of CommonMark.
- **Its own text engine.** The Rust core parses the text, breaks the lines and typesets the math, and the platform draws the result. On iOS, TextKit still lays out what the core does not support yet, such as code blocks.
- **Native text.** Dynamic Type, dark mode, VoiceOver and right-to-left text work without any setup.

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/c07cb17a-82db-40fe-98ec-df72d9debdba">
        <img src="https://github.com/user-attachments/assets/821c4dd8-feac-4c00-9e17-94fc49d90ed8" alt="A formula for the spread of readings, between two lines of text with formulas in them.">
      </picture>
      <p>TeX in a line of text and on its own</p>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/23287155-aaf1-413c-9c1d-90f5efa4c43c">
        <img src="https://github.com/user-attachments/assets/1f39d043-22c5-46fa-a943-0e1167dc5749" alt="A table of rain gauges with a link, bold text and formulas in its cells.">
      </picture>
      <p>Links and formulas in the cells of a table</p>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/397f7426-ff4c-4301-b4cf-f1cb6b1ce028">
        <img src="https://github.com/user-attachments/assets/8bb7a7e1-b460-411a-96cf-b08fc4a908cc" alt="A Swift function in color, below the name of its language and a copy button.">
      </picture>
      <p>Code in the colors of your highlighter</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/9de40344-568c-4770-9502-9d75863d2bb0">
        <img src="https://github.com/user-attachments/assets/17b71ced-53c6-4b25-b044-68614acff114" alt="A selection with its two handles, which runs from a paragraph through a list into a table.">
      </picture>
      <p>A selection from a paragraph into a table</p>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/38cf1b75-c0b9-4a90-b52e-dff743ca0223">
        <img src="https://github.com/user-attachments/assets/fa249d1f-59d3-4cbc-823f-3ef0ac70f487" alt="A reply with indigo headings, teal bullets and an orange line beside a quote.">
      </picture>
      <p>Your own fonts, colors and bullets</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/60e3e8a3-cc0b-4184-b0fc-77123d0f5f56">
        <img src="https://github.com/user-attachments/assets/cbd95a69-c6c5-412c-8aef-57248c2dd401" alt="An Arabic reply whose heading, list and quote start on the right.">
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

The line resolves once 0.1.0 is released. Until then, [build the package from a clone](CONTRIBUTING.md#set-up).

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
