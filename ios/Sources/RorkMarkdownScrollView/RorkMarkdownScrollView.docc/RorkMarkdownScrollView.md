# ``RorkMarkdownScrollView``

Show Markdown documents and views of your app in one scroll view, with one selection over all of them.

## Overview

A ``MarkdownScrollView`` places documents one below the other and mixes them with views of your app. In
a list with a Markdown view in each cell, a selection ends at the edge of its cell. Here it goes from one
document into the next, and a copy holds the text of all of them.

The view also keeps the reader's place while items come, go and grow, opens and closes rows with an
animation, and follows a text at the end while it grows.

The module is a product of its own, so an app without this scroll view does not carry its code. It builds
on the `RorkMarkdown` module, which has the documents, the styles and the views for a single document.

```swift
.product(name: "RorkMarkdownScrollView", package: "rork-markdown")
```

## Topics

### Showing Documents and Views

- <doc:ShowingDocumentsInOneScrollView>
- ``MarkdownScrollView``
