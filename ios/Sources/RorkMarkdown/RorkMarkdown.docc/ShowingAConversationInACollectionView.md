# Showing a Conversation in a Collection View

Put Markdown views in the cells of a UIKit chat, and keep the reader's place while a reply streams.

## Overview

A `UICollectionView` creates only the rows near the visible area, so it suits a chat with more
messages than a `VStack` can lay out when it opens. Give each cell a `UIHostingConfiguration` that
holds a ``Markdown`` view. The cell takes its height from the view and grows with a streaming reply.
A cell can also hold a ``MarkdownView``, which needs no SwiftUI.
[Showing Markdown in UIKit](doc:ShowingMarkdownInUIKit) shows that cell. What this article says about
the place of the reader is true for both.

```swift
@Observable
final class Message: Identifiable {
    let id = UUID()
    var text = ""
    var isComplete = false
}

struct MessageRow: View {
    let message: Message

    var body: some View {
        Markdown(message.text, isComplete: message.isComplete)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

let row = UICollectionView.CellRegistration<UICollectionViewCell, Message> { cell, _, message in
    cell.contentConfiguration = UIHostingConfiguration {
        MessageRow(message: message)
    }
}
```

Create the registration once, such as in `viewDidLoad()`. Dequeue the cell with it in your data
source, and pass it the message of the row.
Use a layout whose rows size themselves, such as a list layout or a compositional layout with
estimated heights. Keep `selfSizingInvalidation` on, which is its default. If you turn it off, a cell
keeps the height that it has when it appears.

### Keep the safe area out of the rows

Leave the `contentInsetAdjustmentBehavior` of the collection view at its default, which keeps the
safe area out of the rows. If you set it to `.never`, a row can lie under the status bar. Its height
then depends on where it lies, because UIKit adds the safe area to the margins of the hosting
configuration. At some places UIKit measures such a row again and again until it stops the app (iOS
26.5 and 27.2 simulators, 2026-12-25). If your chat needs `.never`, register a list cell without a
safe area.

```swift
final class MessageCell: UICollectionViewListCell {
    override var safeAreaInsets: UIEdgeInsets { .zero }
}
```

The cell also works in a layout that is not a list. Do not make it a subclass of
`UICollectionViewCell`, because SwiftUI would then still move the text away from the status bar.

### Update a reply without a new snapshot

Change the text of the message, and set `isComplete` when the reply ends. The message is observable,
so SwiftUI updates the row that shows it, and the cell takes its new height by itself. Apply a
snapshot only when a message comes or goes.

If SwiftUI cannot observe your messages, for example because they are structures, reconfigure the row
of the reply with each piece and when the reply ends. Call `reconfigureItems(_:)` on a snapshot and
apply it, or call `reconfigureItems(at:)` on the collection view if it has no diffable data source.
The cell then stays, and its ``Markdown`` view gets the new text.

If you show a ``MarkdownDocument``, keep one document for each message and change its text. The views
then know that the row still shows the same message, and a reader at the end follows it. Choose a
document if your app also changes earlier parts of a reply, for example to close a link that has not
fully arrived yet.

The row takes the new height of its text at once, without the animation that UIKit gives to other
changes of a row. It moves only if your app lays the list out in an animation of its own. If the last
piece of a text and the buttons below it come in one update, the row takes both at once. To animate
the buttons, show them a moment later, once the row has the height of the text.

### Open at the latest message

Scroll to the end of the content after you apply the first snapshot.

```swift
func scrollToEnd() {
    collectionView.layoutIfNeeded()
    let end = CGRect(x: 0, y: collectionView.contentSize.height - 1, width: 1, height: 1)
    collectionView.scrollRectToVisible(end, animated: false)
}
```

If you apply that snapshot in `viewDidLoad()`, scroll in the first `viewIsAppearing(_:)`. A
scroll in `viewDidLoad()` comes too early, and the chat then opens far above its end (iOS 26.5 and
27.2 simulators, 2026-12-24).

If you scroll to a row instead, call `layoutIfNeeded()` first as well.

```swift
collectionView.layoutIfNeeded()
collectionView.scrollToItem(at: latestMessage, at: .bottom, animated: false)
```

Without that call, the collection view has no rows yet and the scroll does nothing. The chat then
opens at its first message, as a list of labels does (iOS 26.5 and 27.2 simulators, 2027-01-01).

The Markdown views then keep the chat at its end while the rows take their heights and while a reply
grows. If your app adds messages in the same moment, add them before this scroll, and the chat goes
to the end of those messages. Scroll to the end again when the reader sends a message. An animated
scroll goes to the end that the chat has when it begins. If a reply grows meanwhile, the chat follows
it once the scroll is over, so its text moves up by a few lines at once (iOS 26.5 and 27.2
simulators, 2026-12-30). A scroll to the last row is not enough if your layout has space below that
row, such as a section inset or a footer. The chat then stops above its end and does not follow the
reply.

### Keep the reader's place

A reader who is at the end follows it as a reply grows. A reader who is anywhere else keeps their
place in the text, also when the width of the collection view changes, such as when the phone turns.
A reader at the end also stays there when your app adds content below a finished reply, such as a
row of buttons, if a reply has got more text or has ended since they last touched the chat. A
message that your app scrolls to the top of the chat without an animation stays there while the
rows around it take their heights and while it grows, unless the chat is at its end then. None of
this needs code of yours.

A new row with a finished text does not move the reader, as in any list of UIKit, unless a text in
the list has grown since they last touched it. A finished text that your app replaces while they
read it at the end counts too. To show a new row, scroll to it, and the views then follow its text.

If a message takes the place of another row, such as one that says "Anna is typing", remove that row
and add the message in one snapshot or in one call of `performBatchUpdates(_:completion:)`. With two
updates, UIKit takes a reader at the end up as soon as the row is gone, and the message then begins
below the screen. A list of labels does the same (iOS 26.5 and 27.2 simulators, 2027-01-01).

To load older messages above the reader, apply their snapshot with an animation. If your data source
takes no snapshots, call `insertItems(at:)`. Both keep the text where it is. After a snapshot without
an animation, or after `reloadData()`, the reader sees another message. A list of labels does the
same in all four cases (iOS 26.5 and 27.2 simulators, 2026-12-31).

In a `UITableView`, the views only follow the end, once the reader or your app has scrolled to it. A
chat that is too short to scroll stays at its top as a reply grows past the bottom edge. The table
view sets the content offset in all other cases, and a new width can move the text on the screen.

If your app scrolls a table view away from the end with an animation, add new rows before it or once
it has ended. A row that arrives as the scroll begins can make UIKit end the scroll, and the table
view then rests at its end (iOS 26.5 and 27.2 simulators, 2026-12-25).

To scroll a table view to a new row with an animation, call `scrollToRow(at:at:animated:)` instead of
`setContentOffset(_:animated:)`. The rows take their heights during the animation, and the end moves
with them, also in a table of labels. A scroll to the earlier offset then stops above the end, and
the chat does not follow the reply (iOS 26.5 and 27.2 simulators, 2027-01-02).

### Set styles inside the configuration

Put the modifiers of a Markdown view inside the `UIHostingConfiguration`. In a UIKit app, no SwiftUI
view around the collection view can pass them on. If your view of an image or a code block opens a
sheet, let the page present it, as [Showing Images](doc:ShowingImages) describes.

### Lay out long texts before their rows appear

A long text that scrolls into view has an estimated height in its first frame, and the row changes its
height a moment later. If the reader scrolls fast, lay the text out while its row is still away from
the screen. A collection view tells its `prefetchDataSource` which rows come next.

```swift
final class ArticlesViewController: UIViewController, UICollectionViewDataSourcePrefetching {
    private var articles: [Article] = []
    private var environment: EnvironmentValues?
    private var preparations: [IndexPath: Task<Void, Never>] = [:]

    func collectionView(
        _ collectionView: UICollectionView,
        prefetchItemsAt indexPaths: [IndexPath]
    ) {
        guard let environment else { return }
        let width = collectionView.bounds.width - 32
        for indexPath in indexPaths {
            let text = articles[indexPath.item].text
            preparations[indexPath] = Task {
                await Markdown.prepareForDisplay(text, width: width, environment: environment)
            }
        }
    }

    func collectionView(
        _: UICollectionView,
        cancelPrefetchingForItemsAt indexPaths: [IndexPath]
    ) {
        for indexPath in indexPaths {
            preparations.removeValue(forKey: indexPath)?.cancel()
        }
    }
}
```

The width is that of the Markdown view, so take the margins of the row off. In a list, a
`UIHostingConfiguration` has a margin of 16 points on each side.

``Markdown/prepareForDisplay(_:width:environment:)`` also needs the environment of the row. Read it in
a SwiftUI view with the same modifiers.

```swift
struct EnvironmentReader: UIViewRepresentable {
    let onUpdate: (EnvironmentValues) -> Void

    func makeUIView(context: Context) -> UIView { UIView() }

    func updateUIView(_: UIView, context: Context) {
        onUpdate(context.environment)
    }
}

let reader = UIHostingController(
    rootView: EnvironmentReader { [weak self] in self?.environment = $0 }
        .font(.callout)
)
```

Add the controller as a child and put its view behind the collection view. It draws nothing, and
SwiftUI updates it when the reader changes the text size.

### Follow the end in your own way

The Markdown views scroll to the end at once when a reply gets another line. If your app glides
there instead, or follows the end in any other way, leave only that to your app.

```swift
cell.contentConfiguration = UIHostingConfiguration {
    Markdown(message.text, isComplete: message.isComplete)
        .markdownScrollAdjustment(.scrollPosition)
}
```

The views then leave the collection view alone while the reader is at the end, also while your app is
still on its way there. They still keep the text in place for a reader who is anywhere else, and they
keep every reader in place when the phone turns. Pause your own scrolling from the start of the turn
to its end, so that only the views move the collection view then.

If a long reply begins above the visible area, UIKit moves the content offset by its whole growth
(iOS 26.5 and 27.2 simulators, 2026-12-24). An app that glides to the end sets the offset back first.

### Set the content offset yourself

If your layout or your app sets the content offset for every change, turn off the scrolling of the
Markdown views with ``SwiftUICore/View/markdownScrollAdjustment(_:)`` and
``MarkdownScrollAdjustment/never`` inside the configuration. Your app then keeps the reader's place
itself.

A row can change its height more than once after it appears, because a long reply starts with an
estimated height that becomes exact in steps. If the row begins above the visible area, UIKit moves
the content offset by the whole difference (iOS 26.5 and 27.2 simulators, 2026-12-24). That keeps
the text on the screen where it is if the row changed above the reader. Two cases are left for your
app each time the `contentSize` of the collection view changes.

- If the reader was at the end before the change, scroll to the new end.
- If the first visible row is a reply that still streams, it grows below the reader. Set the content
  offset back to the distance from the top of that row that it had before the change.

This collection view does both. It also stays at the end when its size or its insets change, such as
when the phone turns or the keyboard opens. It leaves the offset alone while the reader pulls the
list past its end or while an animated scroll takes the reader away from the end. When a row gets
shorter, UIKit scrolls back to the end with an animation and adds the rest of it to every other
move, so the collection view stops that animation first (iOS 26.5 and 27.2 simulators, 2026-12-24).

The Markdown views keep the place better, because they know where the text is. The collection view
knows only the height of a row. If a picture above the reader in the streaming reply gets a larger
box, the text on the screen moves down. At a new width, only a reader at the end stays in place.
Part of the screen can also be blank for up to a quarter of a second when the phone turns while a
long reply is on the screen (iOS 26.5 and 27.2 simulators, 2026-12-26). The collection view also
goes on following the end while the reader selects text, which the Markdown views don't.

```swift
final class ChatCollectionView: UICollectionView {
    /// Returns the row of the reply that streams.
    ///
    /// Set it when a reply starts and leave it when the reply ends, because the last text can
    /// arrive together with the end.
    var streamingRow: (() -> IndexPath?)? {
        didSet {
            distanceFromTop = nil
        }
    }

    private var wasAtEnd = true
    private var distanceFromTop: CGFloat?
    private var latestSize = CGSize.zero

    override var contentSize: CGSize {
        didSet {
            if contentSize.height != oldValue.height {
                keepPlace()
            }
        }
    }

    override func adjustedContentInsetDidChange() {
        super.adjustedContentInsetDidChange()
        followEnd()
    }

    override func layoutSubviews() {
        if bounds.size == latestSize {
            notePlace()
        }
        super.layoutSubviews()
        if bounds.size != latestSize {
            latestSize = bounds.size
            followEnd()
        }
        notePlace()
    }

    private func notePlace() {
        wasAtEnd = contentOffset.y >= end - 1
        let isFirst = streamingRow?() == indexPathsForVisibleItems.min()
        distanceFromTop = isFirst ? topOfStreamingRow.map { contentOffset.y - $0 } : nil
    }

    private func keepPlace() {
        if wasAtEnd {
            followEnd()
        } else if !isScrollAnimating, let distanceFromTop, let topOfStreamingRow {
            contentOffset.y = min(topOfStreamingRow + distanceFromTop, end)
        }
    }

    private func followEnd() {
        guard wasAtEnd, !isPulledPastEnd else {
            return
        }
        if isScrollAnimating, contentOffset.y > end {
            stopScrollingAndZooming()
        }
        contentOffset.y = end
    }

    private var isPulledPastEnd: Bool {
        (isTracking || isDecelerating) && contentOffset.y > end
    }

    private var end: CGFloat {
        let end = contentSize.height + adjustedContentInset.bottom - bounds.height
        return max(-adjustedContentInset.top, end)
    }

    private var topOfStreamingRow: CGFloat? {
        streamingRow?().flatMap(layoutAttributesForItem(at:))?.frame.minY
    }
}
```

Tell it which row streams when a reply starts. With a diffable data source, the ID of the message
finds the row also after other rows come or go.

```swift
chatView.streamingRow = { dataSource.indexPath(for: reply.id) }
```
