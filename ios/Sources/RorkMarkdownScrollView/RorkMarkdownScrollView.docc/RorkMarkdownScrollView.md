# ``RorkMarkdownScrollView``

Show Markdown documents and views of your app in one scroll view, with one selection over all of them.

## Overview

A ``MarkdownScroll`` of SwiftUI and a ``MarkdownScrollView`` of UIKit place texts one below the other and
mix them with views of your app. In a list with a Markdown view in each row, a selection ends at the edge
of its row. Here it goes from one text into the next, and a copy holds all of them.

The view also keeps the reader's place while items come, go and grow, opens and closes rows with an
animation, and follows a text at the end while it grows.

The module is a product of its own, so an app without this scroll view does not carry its code. It builds
on the `RorkMarkdown` module, which has the documents, the styles and the views for a single document.

```swift
.product(name: "RorkMarkdownScrollView", package: "rork-markdown")
```

## Topics

### Showing Texts and Views with SwiftUI

- <doc:ShowingTextsWithSwiftUI>
- ``MarkdownScroll``

### Showing Documents and Views with UIKit

- <doc:ShowingDocumentsInOneScrollView>
- ``MarkdownScrollView``
