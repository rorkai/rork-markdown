# Showing a Conversation

Show a chat transcript that opens at its latest message.

## Overview

Put the messages of a conversation in a `VStack` inside a `ScrollView`, and give the scroll view a
bottom anchor for its initial offset. The transcript then opens at the latest message. While a reply
streams in, each ``Markdown`` view keeps the transcript at its end if the reader is there, and
otherwise keeps the text that the reader sees in place. A reader at the end also stays there when
the phone turns. In the examples, `Conversation` is an observable model of your app that holds the
messages, and `MessageRow` shows one of them, with a ``Markdown`` view for each reply.

```swift
struct TranscriptView: View {
    let conversation: Conversation

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                ForEach(conversation.messages) { message in
                    MessageRow(message: message)
                }
            }
            .padding()
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
    }
}
```

Once a reply has got more text or has ended, the transcript also stays at its end when your app adds
other content, such as a row of buttons below the finished reply. That ends when the reader touches
the transcript, so a section that opens under a tap does not move away. It starts again when a reply
gets more text. If your app scrolls as it adds the content, the transcript goes where your app
scrolls.

A `LazyVStack` can lose its end when a row appears with an animation, because it first estimates the
height of that row. After that, a reader at the end was above the new row in all 3 runs on the iOS
26.5 simulator and in none of 23 on the iOS 27.2 simulator (2026-12-30).

### Use a stack that lays out every message

A `LazyVStack` creates only the rows near the visible area, and it estimates the height of the
other rows from the rows it has created. If one row is several screens tall, as a long reply is,
that estimate can be far off, and a lazy stack with a bottom anchor then opens away from its end.
Plain SwiftUI views do the same, so this does not depend on ``Markdown``. On the iOS 26.5
simulator, the view below opens inside its tall row, and on the iOS 27.2 simulator it shows a
blank screen (2026-12-13). With a `VStack` in place of the `LazyVStack`, it opens at the last row
on both.

```swift
struct LazyTranscript: View {
    let heights: [CGFloat] = [60, 3_000, 60, 120]

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 20) {
                ForEach(heights.indices, id: \.self) { index in
                    Color.mint.opacity(0.3)
                        .frame(height: heights[index])
                        .overlay(alignment: .bottom) { Text("End of row \(index)") }
                }
            }
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
    }
}
```

Apple's developer forums describe the same behavior in the threads
[741406](https://developer.apple.com/forums/thread/741406),
[839688](https://developer.apple.com/forums/thread/839688) and
[848608](https://developer.apple.com/forums/thread/848608).

A `VStack` lays out every message when the transcript opens, so it knows the height of its content
and opens at the end. That work grows with the number of messages in the stack, so show the latest
messages first and let the reader ask for earlier ones. If your chat is in UIKit, or has to hold all
of its messages, use a collection view as
[Showing a Conversation in a Collection View](doc:ShowingAConversationInACollectionView) describes.

### Follow the end of a lazy stack

A `LazyVStack` may not have created a view for a new row below the screen yet, so a Markdown view in
that row cannot take the reader there. If your chat needs a `LazyVStack`, add an anchor for size
changes to the scroll view. SwiftUI then keeps a reader at the end there, and leaves a reader above
the end in place. On the iOS 26.5 simulator, a row that appeared with an animation still ended up
below the reader in 2 of 20 runs, each in a newly launched app (2026-12-31).

```swift
ScrollView {
    LazyVStack(alignment: .leading, spacing: 20) {
        ForEach(conversation.messages) { message in
            MessageRow(message: message)
        }
    }
    .padding()
}
.defaultScrollAnchor(.bottom, for: .initialOffset)
.defaultScrollAnchor(.bottom, for: .sizeChanges)
```

The price is that each new line of a reply also moves the text at the end while the reader selects
it or rests a finger on it (iOS 26.5 and 27.2 simulators, 2026-12-30). Do not add this anchor to a
feed that loads more pages at its end, because SwiftUI would take the reader to the end of each new
page.

### Show earlier messages

Put a button above the first message that adds an earlier batch of messages to the stack.

```swift
struct TranscriptView: View {
    let conversation: Conversation
    @State private var opensAtEnd = true

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                if conversation.hasEarlierMessages {
                    Button("Show earlier messages") {
                        opensAtEnd = false
                        conversation.showEarlierMessages()
                    }
                    .frame(maxWidth: .infinity)
                }
                ForEach(conversation.messages) { message in
                    MessageRow(message: message)
                }
            }
            .padding()
        }
        .defaultScrollAnchor(opensAtEnd ? .bottom : nil, for: .initialOffset)
    }
}
```

The transcript does not keep the reader's place when the earlier messages appear. The scroll view
keeps its content offset, so after a tap the reader sees the start of the earlier batch, and the
message they were reading moves down by the height of that batch.

The button turns off the bottom anchor before it adds the first batch. On the iOS 26.5 simulator,
SwiftUI applies the initial anchor again when the content changes, until the reader drags the
scroll view (2026-12-13). Without the change, a reader who reaches the top with a tap on the
status bar would land back at the latest message. The iOS 27.2 simulator keeps the offset either
way.

### Let people select over several messages

A selection ends at the edge of its ``Markdown`` view, and so at the edge of its message. If people have
to select from one message into the next, use the `MarkdownScroll` of the `RorkMarkdownScrollView` module
in place of the stack. It also keeps the reader's place when earlier messages appear.
[Showing Texts in One Scroll View with SwiftUI](https://rorkai.github.io/rork-markdown/documentation/rorkmarkdownscrollview/showingtextswithswiftui/)
explains it.

### Let the reader select text while a reply streams

A Markdown view stops following the end of a growing reply while the reader selects text. A scroll
view with a bottom anchor for its initial offset still follows the end by itself until the reader
drags it. On the iOS 26.5 and 27.2 simulators, text that the reader selects at the end of a streaming
reply then moves up with each update (2026-12-13). Selecting text above the end works as usual, and
so does selecting text once the reply is complete.
