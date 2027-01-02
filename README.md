<div align="center">

# rork-markdown

<p><strong>Streaming Markdown on one Rust core.</strong></p>

Renders text, tables, code and math as they arrive. Runs on iOS today. Android is not released yet, and web and desktop are planned.

[![CI](https://img.shields.io/github/actions/workflow/status/rorkai/rork-markdown/ci.yml?branch=main&label=CI&style=flat)](https://github.com/rorkai/rork-markdown/actions/workflows/ci.yml)
[![iOS](https://img.shields.io/badge/iOS-26%2B-000000?style=flat)](#installation)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat)](LICENSE)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/a407ceae-0c9b-4886-97d3-4b0f39e79e6a">
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="https://github.com/user-attachments/assets/25837ecf-405f-48fc-ba7f-17da4a7ee714">
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/0fa8efdb-b1f7-40e4-812e-da198578af16">
  <source media="(prefers-reduced-motion: reduce)" srcset="https://github.com/user-attachments/assets/a66aaa8b-170d-48e4-a114-27dced073a0d">
  <source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="https://github.com/user-attachments/assets/ad206a6e-f66a-41a6-9e5b-94ba3bbebc21">
  <source media="(max-width: 600px)" srcset="https://github.com/user-attachments/assets/7a8ac284-c477-4e87-86cd-f1153c68ebcc">
  <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/eff0fa8a-5811-4150-8256-35fc08a10b6e">
  <img src="https://github.com/user-attachments/assets/deb999d4-1c10-4dac-8542-a0e078b338cb" width="838" alt="Markdown arrives a few characters at a time, and beside it a phone shows them as text, a formula, a table and a code block.">
</picture>

</div>

## What it does

- **Streaming built in.** Pass the whole text each time it grows. The view lays out only the blocks that change, and bold text, code and display formulas usually look right before their closing marks arrive.
- **120 Hz scrolling.** On an iPhone 17 Pro, a chat of 30 messages with formulas and wide tables scrolls [without a dropped frame](docs/Math.md#budgets).
- **One selection.** It runs through text, lists and tables, and it copies as formatted text.
- **GitHub Flavored Markdown.** Tables, task lists, strikethrough and bare links work on top of CommonMark.
- **Its own text engine.** The Rust core parses the text, breaks the lines and typesets the math, and the platform draws the result.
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
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/d7a5d6ef-1968-4515-a87a-b9aead51f440">
        <img src="https://github.com/user-attachments/assets/d200f3b1-ca05-4259-b46e-366954cd849a" alt="A Swift function in color, below the name of its language and a copy button.">
      </picture>
      <p>Code in the colors of your highlighter</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/623e46b7-9ec7-43fa-888b-2e9962c1310c">
        <img src="https://github.com/user-attachments/assets/4011e5fb-a712-470e-95cf-b84c5f35e497" alt="A selection with its two handles, which runs from a paragraph through a list into a table.">
      </picture>
      <p>A selection from a paragraph into a table</p>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/2a1da38c-dbae-4213-a688-9e11d750a264">
        <img src="https://github.com/user-attachments/assets/595c011f-5409-4d06-b360-90f7f25f5023" alt="A document with indigo headings, teal bullets and an orange line beside a quote.">
      </picture>
      <p>Your own fonts, colors and bullets</p>
    </td>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/53e9d98b-09e3-4127-96e0-73b85e914b17">
        <img src="https://github.com/user-attachments/assets/727b7b02-9d0e-4f2b-a4b4-251650b67414" alt="An Arabic document whose heading, list and quote start on the right.">
      </picture>
      <p>Arabic text, with its bullets on the right</p>
    </td>
  </tr>
</table>

`make demo` opens the demo app on a simulator, and [Documentation](#documentation) links the guides.

## Installation

You need iOS 26 and Xcode 26 or later. Add the package in `Package.swift`, or by its URL in Xcode, and depend on the `RorkMarkdown` product. To show many texts in one scroll view with one selection, also depend on `RorkMarkdownScrollView`. It has `MarkdownScroll` for SwiftUI and `MarkdownScrollView` for UIKit.

```swift
.package(url: "https://github.com/rorkai/rork-markdown", exact: "0.1.0-beta.29"),
```

The API can still change before 0.1.0, so pin the exact version.

The Android library is not released yet. [Its README](android/README.md) explains how to build it from this repository.

## Usage

```swift
Markdown(text, isComplete: isComplete)
```

`Markdown` is a SwiftUI view. Pass it the whole text so far, and set `isComplete` once the text stops growing. For a document that is already whole, `Markdown(text)` is enough. In a `ScrollView`, a reader at the end follows the text as it grows.

The text can come from a stream, such as the reply of a language model. [StreamingDocument.swift](ios/Demo/Demo/StreamingDocument.swift) in the demo app collects one.

An app can add entries to the menu of selected text. An entry gets the selection as plain text and as Markdown.

```swift
Markdown(message.text)
    .markdownEditMenu { selection, suggestedActions in
        let quote = UIAction(title: "Quote") { _ in
            draft.quote(selection.markdown)
        }
        return UIMenu(children: [quote] + suggestedActions)
    }
```

A tap on the box of a task runs an action if the app sets one. The view shows what its text says, so the action changes the text.

```swift
Markdown(note.text)
    .markdownTaskAction { task in
        task.toggle(in: &note.text)
    }
```

## Documentation

The [documentation](https://rorkai.github.io/rork-markdown/) describes the newest release.

- [Overview](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdown/) says what the view shows, what it leaves out and how to change its look. Its Topics are the list of the public API.
- [Showing a Conversation](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdown/showingaconversation/) shows how a chat in SwiftUI opens at its latest message and stays at its end.
- [Showing Markdown in UIKit](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdown/showingmarkdowninuikit/) puts a `MarkdownView` into the cells of a list, without SwiftUI.
- [Showing a Conversation in a Collection View](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdown/showingaconversationinacollectionview/) does the same for a chat in UIKit, and for a table view.
- [Showing Documents in One Scroll View](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdownscrollview/showingdocumentsinonescrollview/) lets people select from one document into the next, and mixes the documents with views of your app.
- [Showing Math](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdown/showingmath/) lists the delimiters and the TeX commands that the view reads.
- [Showing Images](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdown/showingimages/) explains how your app loads the pictures and gives them their size.
- [Drawing Code Blocks with Your Own Views](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdown/drawingcodeblockswithyourownviews/) explains how to show a chart or a diagram in place of a code block.

## How it works

Text passes through three layers. The parser keeps it as blocks and reports the ones that a new piece changed. The layout turns their paragraphs into glyphs and lines at exact positions. The platform draws them, and it answers selection and VoiceOver from the same positions. The first two layers are the Rust core, which every platform shares. Only the third one is written for each platform, and so far for iOS and Android.

[Engineering.md](docs/Engineering.md) describes the design and its rules, and [CONTRIBUTING.md](CONTRIBUTING.md) helps you to make a change. Report a security problem as [SECURITY.md](SECURITY.md) explains.

## License

rork-markdown is available under the [Apache License 2.0](LICENSE). It includes code and data under other licenses, so an app that ships it reproduces [NOTICE](NOTICE), for example on an acknowledgments screen.
