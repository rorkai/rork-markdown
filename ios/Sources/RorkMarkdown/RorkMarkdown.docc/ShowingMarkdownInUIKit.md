# Showing Markdown in UIKit

Put Markdown into the cells of a list, or anywhere else in a UIKit interface, without SwiftUI.

## Overview

Use ``Markdown`` in SwiftUI, also inside a `UIHostingConfiguration`, and ``MarkdownView`` in UIKit.

A ``MarkdownView`` is a `UIView` that shows a ``MarkdownDocument``. The document holds the text and
its layout, and the view gives it a width and a look. Keep the documents next to your own data, one
for each row, and give a cell the document of the row that it shows.

```swift
import RorkMarkdown
import UIKit

@MainActor
final class Note {
    let document: MarkdownDocument

    init(_ text: String) {
        document = MarkdownDocument(text)
    }
}

final class NoteCell: UICollectionViewCell {
    static let margins = UIEdgeInsets(top: 8, left: 16, bottom: 8, right: 16)

    let markdownView = MarkdownView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        markdownView.frame = contentView.bounds.inset(by: Self.margins)
        markdownView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        contentView.addSubview(markdownView)
    }

    required init?(coder: NSCoder) {
        fatalError("NoteCell is created in code only.")
    }

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        let margins = Self.margins
        let width = layoutAttributes.size.width - margins.left - margins.right
        let height = markdownView.sizeThatFits(CGSize(width: width, height: .infinity)).height
        layoutAttributes.size.height = height + margins.top + margins.bottom
        return layoutAttributes
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        markdownView.document = nil
    }
}

var configuration = MarkdownView.Configuration()
configuration.font = .preferredFont(forTextStyle: .callout)

let row = UICollectionView.CellRegistration<NoteCell, Note> { cell, _, note in
    cell.markdownView.configuration = configuration
    cell.markdownView.document = note.document
}
```

Use a layout whose rows size themselves, such as a list layout or a compositional layout with
estimated heights. The cell above asks the view for its height and needs no constraints. The
autoresizing mask keeps the margins. Prefer it to a frame that you set in `layoutSubviews()`, because
a row that grows with streamed text then takes less work.

### Size a cell with constraints

If the cell uses Auto Layout, pin the view to the content view with constraints, and set
``MarkdownView/preferredMaxLayoutWidth`` before UIKit measures the cell. Auto Layout otherwise asks
for the height before the view has a width, and the row gets a wrong height at first.

```swift
override func preferredLayoutAttributesFitting(
    _ layoutAttributes: UICollectionViewLayoutAttributes
) -> UICollectionViewLayoutAttributes {
    markdownView.preferredMaxLayoutWidth = layoutAttributes.size.width - 32
    return super.preferredLayoutAttributesFitting(layoutAttributes)
}
```

In a table view, override
`systemLayoutSizeFitting(_:withHorizontalFittingPriority:verticalFittingPriority:)` of the cell and
set the width there in the same way.

### Open a page at its end

A page that shows its text in a `UIScrollView` opens at its top. To open it at its end, scroll there in
the first `viewIsAppearing(_:)`. Give the view its width before the scroll, because without one it has
no height and the page seems to fit on the screen.

```swift
override func viewIsAppearing(_ animated: Bool) {
    super.viewIsAppearing(animated)
    guard !hasAppeared else {
        return
    }
    hasAppeared = true
    markdownView.preferredMaxLayoutWidth = view.bounds.width - 32
    scrollView.layoutIfNeeded()
    let end = CGRect(x: 0, y: scrollView.contentSize.height - 1, width: 1, height: 1)
    scrollView.scrollRectToVisible(end, animated: false)
    markdownView.preferredMaxLayoutWidth = 0
}
```

The `0` at the end lets the view take the width of the page again, because the page would otherwise be
too tall after the phone turns. In this example, the margins of the view are 16 points on each side. If
the page has several Markdown views, give each of them its width.

The reader then follows the end as the text grows. On a page whose text still fits on the screen, they
follow it without a scroll of yours once the text grows.

### Know when the first height is an estimate

A short text has its exact height at once. The views that appear in the same frame can together
spend about 4 milliseconds on laying out text. What does not fit into that time gets an estimated
height first. The text is then laid out away from the main thread, and the row changes its height
a moment later. The text on the screen stays where it is, but the scroll bar jumps a little.

To have the exact height from the start, lay the documents out before their rows appear. A collection
view tells its `prefetchDataSource` which rows come next.

```swift
func collectionView(
    _ collectionView: UICollectionView,
    prefetchItemsAt indexPaths: [IndexPath]
) {
    let traits = collectionView.traitCollection
    let width = collectionView.safeAreaLayoutGuide.layoutFrame.width - 32
    for indexPath in indexPaths {
        let document = notes[indexPath.item].document
        Task {
            await document.prepareForDisplay(
                width: width,
                configuration: configuration,
                compatibleWith: traits
            )
        }
    }
}
```

The width is that of the Markdown view. A compositional layout keeps its rows inside the safe area,
so the example takes the width of that area and subtracts the margins of the cell. At any other
width the row lays its text out once more.

The document keeps its layout, so a row that comes back to the screen has the exact height at once.

### Free memory in a long list

The layout of a row takes several times the memory of its text. In a list of hundreds of rows, call
``MarkdownDocument/discardContentIfPossible()`` for the rows that are far from the screen. The
document keeps its height, so the list does not move.

```swift
func collectionView(
    _ collectionView: UICollectionView,
    didEndDisplaying cell: UICollectionViewCell,
    forItemAt indexPath: IndexPath
) {
    let first = collectionView.indexPathsForVisibleItems.map(\.item).min() ?? 0
    let distance = indexPath.item < first ? -20 : 20
    let far = indexPath.item + distance
    if notes.indices.contains(far) {
        notes[far].document.discardContentIfPossible()
    }
}
```

The example frees the row that is 20 rows behind the one that just left the screen. The call would do
nothing for the row that just left, because its cell keeps the document until the collection view
reuses the cell. A distance also helps a reader who scrolls back a little, because each row that comes
back without its layout has to be laid out again. The `prefetchDataSource` above does that away from
the main thread. Otherwise the row does it on the main thread before it shows.

### Set the heights of the rows yourself

If your layout knows the height of each row, read it from ``MarkdownDocument/height`` once the
document is prepared, and round it up to whole pixels. ``MarkdownDocument/layoutChangeHandler`` tells
you when the height changes, for example because the text grew.

Set `selfSizingInvalidation` of the collection view or the table view to `.disabled`. Otherwise the
view has its cell measured after each change of its height, to check that the row still fits. A row
that your layout sizes does not need that.

### Stream text into a row

Create the document with `isComplete: false`, append each piece of text as it arrives, and call
``MarkdownDocument/finish()`` at the end. The view on the screen shows the new text, and its cell
takes the new height. You need no new snapshot.

```swift
let document = MarkdownDocument(isComplete: false)
for try await piece in pieces {
    document.append(piece)
}
document.finish()
```

Keep one document for each message, also if your app gets the whole text again with every piece. Set
``MarkdownDocument/text`` then, and a reader at the end follows it like appended text.

The view keeps the reader's place while the text grows, as
[Showing a Conversation in a Collection View](doc:ShowingAConversationInACollectionView) describes.
Choose what it leaves to your app with ``MarkdownView/scrollAdjustment``.

### Show a document in one view at a time

If several views on the screen have the same document, the one that got it last shows it. The others
keep their height and turn empty until that view goes away. A list can therefore make a new cell for
a row before it lets go of the old one, and a row shows its document again when a page over it
closes. The row is empty while the page slides in or the reader swipes it back. If your app shows
both at once, during such a transition or side by side, give each view a document of its own.

### Let people select over several documents

A selection ends at the edge of its view, and so at the edge of its cell. If people have to select from
one document into the next, use the `MarkdownScrollView` of the `RorkMarkdownScrollView` module in
place of the list.
[Showing Documents in One Scroll View](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdownscrollview/showingdocumentsinonescrollview/)
explains it.

### Change the look

``MarkdownView/Configuration`` has a property for each modifier that changes the look of a
``Markdown`` view. Its fonts and colors are `UIFont` and `UIColor`. A font from
`UIFont.preferredFont(forTextStyle:)` or `UIFontMetrics` follows the text size of the reader. The
styles, such as a ``MarkdownHeadingStyle``, are the ones that a ``Markdown`` view takes, so they
return SwiftUI fonts and colors. The math delimiters are not part of the look. They decide how the
text is read, so you pass them to the document when you create it.

```swift
struct CompactHeadings: MarkdownHeadingStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlock {
        configuration.content.font(.headline)
    }
}

var configuration = MarkdownView.Configuration()
configuration.textColor = .secondaryLabel
configuration.textAttributes[.link] = AttributeContainer().foregroundColor(.systemOrange)
configuration.headingStyle = CompactHeadings()
```

Styles return values and no view, so they cost nothing for each row. An image renderer and the two
code block renderers that return SwiftUI views need a hosting controller for each image or block near
the screen. In a list that scrolls fast, draw code with a ``MarkdownCodeBlockUIViewRepresentable``.
The SwiftUI views of a renderer do not get values that your app sets in a SwiftUI environment, so
keep what they need in the renderer.
