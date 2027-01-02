# Showing Images

Draw the images of a document with a view of your own, without moving the text when one arrives.

## Overview

A ``Markdown`` view loads nothing from the network by itself, so an image shows its alternative
text until you give the view a renderer. The renderer tells how large the frame of each image is and
makes the view that shows in it. Your view decides where the picture comes from, what stands in for
it while it loads and what a tap does.

```swift
struct PhotoRenderer: MarkdownImageRenderer {
    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        .unknown
    }

    func makeBody(image: MarkdownImage) -> some View {
        PhotoView(source: image.source)
            .clipShape(.rect(cornerRadius: 12))
            .accessibilityLabel(image.alternativeText)
    }
}

Markdown(note.text, isComplete: note.isComplete)
    .markdownImageRenderer(PhotoRenderer())
```

A frame wraps with the text around it, inside lists and quotes too. An image between words that is
no higher than ``MarkdownImageContext/lineHeight`` lies in the middle of the letters and leaves its
line as it is. The line grows to hold a higher one.

### Tell the size once the picture is there

The layout asks for the size before your view exists. If your app does not know it by then, return
``MarkdownImageSize/unknown``. An image in a paragraph of its own then gets a frame in the shape
3:2, and one between words a square as high as the letters. Your view tells the size once it has the
picture:

```swift
struct PhotoView: View {
    let source: String
    @State private var photo: UIImage?

    var body: some View {
        Color(.secondarySystemFill)
            .overlay {
                if let photo {
                    Image(uiImage: photo)
                        .resizable()
                        .scaledToFit()
                }
            }
            .markdownImageSize(photo?.size)
            .task {
                photo = await PhotoCache.shared.load(source)
            }
    }
}
```

The frame then takes the shape of the picture. A picture that is alone shows at its own size, but no
wider than its line and at most twice as high as that. One between words is at most as high as the
letters. The Markdown view keeps the text that the reader sees in place while a frame above it
changes. An `AsyncImage` does not tell the size of its picture, so load the picture yourself.

The view can tell another size later, for example that of the full picture after a small preview.
The document remembers the size for every image with the same address, also while the view does not
exist. A ``MarkdownDocument`` that you keep for a row in a list therefore has the right frames when
the row comes back.

### Choose the size before the picture loads

If your app knows the size, or wants the same frame for every picture, return
``MarkdownImageSize/fixed(_:)``. Nothing moves then when the picture arrives. Take the size from the
width that ``MarkdownImageContext`` offers, a fixed ratio or a size that the address states:

```swift
nonisolated func size(
    of image: MarkdownImage,
    in context: MarkdownImageContext
) -> MarkdownImageSize {
    guard image.isAlone else {
        return .fixed(CGSize(width: context.lineHeight, height: context.lineHeight))
    }
    return .fixed(context.size(fitting: 3 / 2, maximumHeight: 320))
}
```

``MarkdownImage/isAlone`` tells a photo in a paragraph of its own from a small image between words.
Fit the picture into the frame, or fill the frame and clip the picture.

``MarkdownImage/isAlone`` says only what shares the line. A photo after a label, such as "Cover:", is
not alone, so look at the address too if your documents hold such photos. While the text grows, an
icon that starts a line is alone until the text after it arrives, and its frame then changes.

A fixed frame never changes by itself. To give an image another one later, give the view a renderer
with another value. The Markdown view compares it with the old one. When they differ, it lays out the
paragraphs with images again and keeps the text that the reader sees in place. The views of the
images keep their state, so a picture that has loaded stays. If you write `==` yourself, for example
to leave a closure out of the comparison, mark it `nonisolated`, as `size(of:in:)` is. Leave out only
a closure that always does the same, because the view keeps the old renderer when the two are equal.

While the text grows, an image shows nothing until its whole address has arrived. Its frame appears
then.

### Show images in tables

A column is as wide as the widest frame in it, and the views of the images scroll sideways with the
text of the table. A table with many badges therefore scrolls instead of shrinking them to the
screen.

A table can have many more columns than fit on the screen. The Markdown view makes the view of an
image in a hidden column once the reader scrolls to within half the width of the table's card, so
the picture does not load before that. If your app returned ``MarkdownImageSize/unknown``, the column
can then get wider.

A frame never depends on how wide its column is. If your app returns
``MarkdownImageSize/unknown``, a badge that is alone shows at its own size, up to 16 times the size of
the letters in width. A large picture that is alone takes an equal part of the text's width for each
column, so two screenshots side by side fill the width of a phone. Until the picture is there, its
frame is a square of 20 points, or as high as the letters if they are higher. A row of badges then
keeps its height when they arrive. An image beside words is at most as high as the letters, as in a
paragraph.

If your app chooses the size, ``MarkdownImageContext/maximumWidth`` is that equal part, but at least 8
times the size of the letters. A `<br>` in a cell ends a line, so a picture above its caption counts
as alone.

### Choose which addresses to load

The text decides which images it has, and your app may show text that it did not write. A request for
an image tells the server that the text was opened, and the address can carry data to that server.
Load only from the servers that you trust, and return ``MarkdownImageSize/alternativeText`` for every
other image:

```swift
nonisolated func size(
    of image: MarkdownImage,
    in context: MarkdownImageContext
) -> MarkdownImageSize {
    guard let url = URL(string: image.source), url.scheme == "https",
        url.host() == "images.example.com"
    else {
        return .alternativeText
    }
    return .unknown
}
```

A server can redirect the request to another one. If a server that you trust does so, check the new
address as well.

### Show loaded images at once

The Markdown view makes your view when the image comes within half a screen of the visible area, and
drops it with its state once the image is farther away. A picture that comes back starts from the
first state of your view again. Keep the pictures that loaded in a cache in memory, and read the
cache when your view is created, so that the first frame shows the picture and not its placeholder:

```swift
struct PhotoView: View {
    let source: String
    @State private var photo: UIImage?

    init(source: String) {
        self.source = source
        _photo = State(initialValue: PhotoCache.shared.photo(for: source))
    }

    var body: some View {
        Color(.secondarySystemFill)
            .overlay {
                if let photo {
                    Image(uiImage: photo)
                        .resizable()
                        .scaledToFit()
                }
            }
            .markdownImageSize(photo?.size)
            .task {
                if photo == nil {
                    photo = await PhotoCache.shared.load(source)
                }
            }
    }
}
```

Your view can show a notice in the same frame when a picture cannot load. If the address alone tells
that, return a smaller frame for it.

### Keep many images on a screen cheap

Each picture is a SwiftUI view with a hosting controller of its own. The Markdown view makes the views
on the screen in the frame that first shows them, up to 40 in one frame. The others on the screen and
those near it follow one after another in spare time. Making and dropping the view of a small picture
took a Mac about a millisecond (iOS 27.2 simulator, 2027-01-02), so nobody notices a few of them on a
screen.

With dozens of them on a screen, such as in a long table of badges, a fast scroll can need several
views in one frame, and that frame comes late. Keep the views of such pictures simple, for example an
`Image` without a shadow, a blur or an animation. If your app shows documents that hold little else
than badges, it can also return ``MarkdownImageSize/alternativeText`` for these addresses.

A text can hold thousands of tiny images, so their views have a limit. All Markdown views on the
screen together show at most 800 images at a time, and each of them at most the 400 nearest to what
the reader sees. Another image keeps its empty frame until some of them leave the screen.

### Handle taps

A button in your view takes its own taps. A tap on an image inside a link opens the link unless your
view handles the tap, and a long press opens the link's menu. The reader can select an image together
with the text around it, but no selection starts on one. A copied image is its alternative text.

### Show a picture full screen

Your view can present a sheet or a full-screen cover, with one limit. If the Markdown view is in the
cell of a collection view or a table view that gets its content from a `UIHostingConfiguration`,
SwiftUI shows an error symbol in place of a `NavigationStack` in that sheet or cover (iOS 26.5 and
27.2, 2026-12-23). The reader then has no button that closes the cover. A view of a code block that you
draw has the same limit.

Let the page present the picture instead. Your view tells the page which picture was tapped, and the
view that holds the collection view shows the cover:

```swift
@Observable
final class PhotoPresenter {
    var photo: OpenPhoto?
}

struct ConversationPage: View {
    @State private var presenter = PhotoPresenter()

    var body: some View {
        ConversationList(presenter: presenter)
            .fullScreenCover(item: $presenter.photo) { photo in
                NavigationStack {
                    PhotoPage(source: photo.source)
                }
            }
    }
}
```

The environment of the page does not reach the cells, so give the content of each cell the presenter
with `environment(_:)`. The view of the picture reads it with `@Environment(PhotoPresenter.self)` and
sets `photo` when the reader taps.

### Keep the text of your view readable

Your view reads the environment of the Markdown view, so its text takes the font and the line height
that you set there. A line height in points that suits the Markdown can cut off a larger font. Undo it
with `lineHeight(nil)` on a view that holds text of its own, such as a notice.

### Make your view accessible

VoiceOver reads the alternative text of an image as part of the sentence around it. It then reaches
the links of the paragraph and the elements of your view, so a button in your view can be activated.
Give your view the alternative text as its label. While an image is far from the visible area, your
view does not exist yet, and VoiceOver finds an element with the alternative text in its place. An
image without alternative text has no such element.

An image in a link is one element with the link, which reads the alternative text and opens the
link. VoiceOver does not find the controls of your view there. If the image has no alternative text,
VoiceOver reads the address of the link.

Each cell of a table is one element, which reads the alternative texts of its images among the words.
A double tap on it touches the image, so a view that opens the picture still does. VoiceOver does not
find the separate controls of your view there.

Smart Invert leaves the colors of your view as they are.
