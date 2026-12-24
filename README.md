<div align="center">

# rork-markdown

<picture>
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/05c59c96-354f-4278-aad2-ccf835cca1fa">
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="https://github.com/user-attachments/assets/d140985e-3339-476e-8f13-89384b505ebd">
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/6cf079cf-b72f-491d-b135-25c574be7206">
  <source media="(prefers-reduced-motion: reduce)" srcset="https://github.com/user-attachments/assets/a0a9d0a9-3699-4415-ae25-5d80771a2e28">
  <source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/9942cebb-41ca-4de3-9a0a-812a64b2ebd9">
  <source media="(max-width: 600px)" srcset="https://github.com/user-attachments/assets/b6c9c62f-0616-48e7-a570-eaafb4095687">
  <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/85f73e9b-df4b-4e63-b5f1-69b50a44bc30">
  <img src="https://github.com/user-attachments/assets/f82adf47-d141-41db-9980-22cd9ee3a532" width="838" alt="Markdown arrives a few characters at a time, and beside it a phone shows the reply as text, a formula, a table and a code block.">
</picture>

<p><strong>A SwiftUI view for Markdown that streams in, such as the reply of a language model.</strong></p>

[![CI](https://img.shields.io/github/actions/workflow/status/rorkai/rork-markdown/ci.yml?branch=main&label=CI&style=flat)](https://github.com/rorkai/rork-markdown/actions/workflows/ci.yml)
[![iOS](https://img.shields.io/badge/iOS-26%2B-000000?style=flat)](#installation)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat)](LICENSE)

</div>

```swift
import RorkMarkdown
import SwiftUI

struct ReplyView: View {
    let text: String
    let isComplete: Bool

    var body: some View {
        ScrollView {
            Markdown(text, isComplete: isComplete)
                .padding()
        }
    }
}
```

Pass the whole text each time it grows. The view lays out only the blocks that change, and a reader at the end follows the reply. [A file of the demo app](ios/Demo/Demo/StreamingReply.swift) shows how to collect the pieces of a reply from a stream.

On an iPhone 17 Pro, a chat of 30 replies with formulas and wide tables scrolls at 120 Hz [without a dropped frame](docs/Math.md#budgets).

## What it shows

The view reads CommonMark, with the tables, task lists and strikethrough of GitHub, and TeX math.

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/c07cb17a-82db-40fe-98ec-df72d9debdba">
        <img src="https://github.com/user-attachments/assets/821c4dd8-feac-4c00-9e17-94fc49d90ed8" alt="A formula for the spread of readings, between two lines of text with formulas in them.">
      </picture>
      <p><strong>Math</strong><br>TeX formulas, in a line of text or on their own.</p>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/23287155-aaf1-413c-9c1d-90f5efa4c43c">
        <img src="https://github.com/user-attachments/assets/1f39d043-22c5-46fa-a943-0e1167dc5749" alt="A table of rain gauges with a link, bold text and formulas in its cells.">
      </picture>
      <p><strong>Tables</strong><br>Columns fit their text, and wide tables scroll.</p>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/397f7426-ff4c-4301-b4cf-f1cb6b1ce028">
        <img src="https://github.com/user-attachments/assets/8bb7a7e1-b460-411a-96cf-b08fc4a908cc" alt="A Swift function in color, below the name of its language and a copy button.">
      </picture>
      <p><strong>Code</strong><br>A copy button, and colors from your highlighter.</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/9de40344-568c-4770-9502-9d75863d2bb0">
        <img src="https://github.com/user-attachments/assets/17b71ced-53c6-4b25-b044-68614acff114" alt="A selection with its two handles, which runs from a paragraph through a list into a table.">
      </picture>
      <p><strong>Selection</strong><br>One selection runs through text, lists and tables.</p>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/38cf1b75-c0b9-4a90-b52e-dff743ca0223">
        <img src="https://github.com/user-attachments/assets/fa249d1f-59d3-4cbc-823f-3ef0ac70f487" alt="A reply with indigo headings, teal bullets and an orange line beside a quote.">
      </picture>
      <p><strong>Your own style</strong><br>Fonts, colors and spacing for each kind of block.</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/60e3e8a3-cc0b-4184-b0fc-77123d0f5f56">
        <img src="https://github.com/user-attachments/assets/cbd95a69-c6c5-412c-8aef-57248c2dd401" alt="An Arabic reply whose heading, list and quote start on the right.">
      </picture>
      <p><strong>Right to left</strong><br>Arabic text with its lists, quotes and tables mirrored.</p>
    </td>
  </tr>
</table>

VoiceOver reads tables and formulas too, the text follows Dynamic Type, and a long press on a link opens a menu. The [overview](ios/RorkMarkdown/RorkMarkdown.docc/RorkMarkdown.md) lists everything that the view shows and what it leaves out, and [Showing Math](ios/RorkMarkdown/RorkMarkdown.docc/ShowingMath.md) lists the TeX commands. `make demo` opens the demo app on a simulator.

## Installation

You need iOS 26 and Xcode 26 or later. Add the package in `Package.swift`, or by its URL in Xcode, and depend on the `RorkMarkdown` product.

```swift
.package(url: "https://github.com/rorkai/rork-markdown", from: "0.1.0"),
```

The line resolves once 0.1.0 is released. Until then, [build the package from a clone](CONTRIBUTING.md#set-up).

## How it works

A parser in Rust takes each new piece of text and returns only the blocks that changed. It briefly holds back a marker that is still half-written, such as the opening `**` of bold text, so raw syntax rarely flashes on the screen. The core also breaks the lines and typesets the formulas, and Swift draws them. An Android view on the same core is planned.

[Engineering.md](docs/Engineering.md) describes the design and its rules, and [CONTRIBUTING.md](CONTRIBUTING.md) helps you to make a change. Report a security problem as [SECURITY.md](SECURITY.md) explains.

## License

rork-markdown is available under the [Apache License 2.0](LICENSE). It includes code and data under other licenses, so an app that ships it reproduces [NOTICE](NOTICE), for example on an acknowledgments screen.
