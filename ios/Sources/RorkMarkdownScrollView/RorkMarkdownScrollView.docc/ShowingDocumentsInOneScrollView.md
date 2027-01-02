# Showing Documents in One Scroll View

Show a list of documents and views of your app, change it with animations, and let people select across
all of it.

## Overview

This view controller shows notes, some of them with a photo. A new note opens at the end, and a tap on
a box checks the task in its text.

```swift
import RorkMarkdown
import RorkMarkdownScrollView
import SwiftUI
import UIKit

@MainActor
final class Note {
    let id = UUID()
    let document: MarkdownDocument
    let photo: URL?

    init(_ document: MarkdownDocument, photo: URL? = nil) {
        self.document = document
        self.photo = photo
    }
}

final class NotesViewController: UIViewController {
    private let scrollView = MarkdownScrollView(frame: .zero)
    private var notes: [Note] = []

    override func viewDidLoad() {
        super.viewDidLoad()
        scrollView.frame = view.bounds
        scrollView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        scrollView.opensAtEnd = true
        scrollView.taskHandler = { [weak self] _, task, id in
            if let note = self?.notes.first(where: { $0.id == id as? UUID }) {
                task.toggle(in: &note.document.text)
            }
        }
        view.addSubview(scrollView)
    }

    func add(_ note: Note) {
        notes.append(note)
        scrollView.apply(notes.map(section))
        scrollView.scrollToEnd(animated: true)
    }

    private func section(for note: Note) -> MarkdownScrollView.Section {
        var items = [MarkdownScrollView.Item(id: note.id, document: note.document)]
        if let photo = note.photo {
            items.append(
                .init(id: "photo \(note.id)", estimatedHeight: 200) { AsyncImage(url: photo) }
            )
        }
        var section = MarkdownScrollView.Section(id: note.id, items: items)
        section.margins = .init(top: 8, leading: 16, bottom: 8, trailing: 16)
        return section
    }
}
```

Keep the documents in your own data, one for each item. Each section and each item needs an id of its
own, and the app stops with a message if two have the same one. The ids can have different types, so a
handler casts the id that it gets, as `taskHandler` does above.

### Change the list

Call ``MarkdownScrollView/apply(_:animatingDifferences:anchor:)`` with all sections each time one of
them comes, goes or moves. The view compares the ids, opens what is new, closes what is gone, and keeps
the reader's text in place. An item also shows a new view or another look after such a call.

A document that gets another text needs no call, because the view follows its documents by itself. Text
that still streams in is an example.

```swift
func addNote(from pieces: some AsyncSequence<String, any Error>) async throws {
    let document = MarkdownDocument(isComplete: false)
    add(Note(document))
    defer {
        document.finish()
    }
    for try await piece in pieces {
        document.append(piece)
    }
}
```

### Go to the end or to an item

``MarkdownScrollView/scrollToEnd(animated:)`` shows the end with all margins below it. The reader then
follows the text that grows there, until they scroll up or select text. Leave the call out for an item
that the reader didn't add, such as a note from another person, so that it doesn't interrupt someone
who reads further up.

``MarkdownScrollView/scrollToItem(_:at:animated:)`` shows an item, such as the one that a search found.
An item far away has an estimated height, and the view corrects its way as it learns the real ones.

### Keep the last item above a text field

Let the scroll view fill the page, and put the field on the `keyboardLayoutGuide` of the view, so that
it moves with the keyboard. The content then has to end above the field, which is what the inset in
this page does.

```swift
final class NotesPage: UIViewController {
    private let scrollView = MarkdownScrollView(frame: .zero)
    private let field = UITextField()

    override func viewDidLoad() {
        super.viewDidLoad()
        scrollView.frame = view.bounds
        scrollView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        scrollView.keyboardDismissMode = .interactive
        view.addSubview(scrollView)

        field.placeholder = "Add a note"
        field.borderStyle = .roundedRect
        field.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(field)
        let margins = view.layoutMarginsGuide
        let keyboard = view.keyboardLayoutGuide
        NSLayoutConstraint.activate([
            field.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            field.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
            field.bottomAnchor.constraint(equalTo: keyboard.topAnchor, constant: -8),
        ])
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let covered = view.bounds.maxY - field.frame.minY - view.safeAreaInsets.bottom
        scrollView.contentInset.bottom = covered
        scrollView.verticalScrollIndicatorInsets.bottom = covered
    }
}
```

A reader at the end stays there when the keyboard opens or closes, and any other reader keeps the text
at the top of the screen.

### Open and close a row

A row that opens is a section with a title and, while it is open, a second item for its body. Pass the
id of the title as the anchor. The title then stays under the finger, and the rows below it move.

```swift
private func section(for step: Step) -> MarkdownScrollView.Section {
    let title = MarkdownScrollView.Item(id: step.id) { [weak self] in
        Button(step.title) { self?.toggle(step) }
            .accessibilityValue(step.isOpen ? "Expanded" : "Collapsed")
    }
    var items = [title]
    if step.isOpen {
        items.append(.init(id: "body \(step.id)", document: step.document))
    }
    return MarkdownScrollView.Section(id: step.id, items: items)
}

private func toggle(_ step: Step) {
    step.isOpen.toggle()
    scrollView.apply(steps.map(section), anchor: step.id)
}
```

The scroll view keeps the closure that makes a SwiftUI view, so let it hold your view controller weakly.

VoiceOver reads the value of the title, so a person hears whether the row is open. In a view of UIKit,
set `accessibilityExpandedStatus` instead.

### Put items on a background

The items of a section share its margins, its width and its
``MarkdownScrollView/Section/background``. With ``MarkdownScrollView/Section/hugsContent``, the
background is only as wide as the text needs, as around a short note at the trailing side.

```swift
var section = MarkdownScrollView.Section(id: note.id, items: items)
section.margins = .init(top: 8, leading: 64, bottom: 8, trailing: 16)
section.alignment = .trailing
section.hugsContent = true
section.maximumWidth = 420
section.background = .listCell()
```

### Show views of your app

A view gets the width of its section and takes the height that it needs. Two things differ from a
view that is always on the screen.

- The scroll view uses a view for other items once its own is more than a screen away. Keep what has to
  last in your data, and not in the `@State` of a SwiftUI view.
- While a row changes its height, SwiftUI centers the content in the space that the row has at that
  moment. Add `.frame(minHeight: 0, maxHeight: .infinity, alignment: .top)` to keep it at the top.

Give the item a text if the view stands for something that belongs into a copy, such as the address
below a map. A selection then includes the view and highlights it.

### Load older items

``MarkdownScrollView/visibleItemIDs`` tells you which items are on the screen. Apply the older ones with
the others, and the reader keeps the text that they see.

To load them as the first item comes on the screen, let the view controller adopt `UIScrollViewDelegate`
and set `scrollView.delegate = self` in `viewDidLoad()`. UIKit calls the delegate for each move of the
content, so a flag makes sure that one page loads at a time.

```swift
private var canLoadOlderNotes = true

func scrollViewDidScroll(_ scrollView: UIScrollView) {
    guard canLoadOlderNotes, let first = notes.first,
        self.scrollView.visibleItemIDs.contains(first.id)
    else {
        return
    }
    canLoadOlderNotes = false
    Task {
        let older = await olderNotes(than: first)
        notes.insert(contentsOf: older, at: 0)
        self.scrollView.apply(notes.map(section), animatingDifferences: false)
        canLoadOlderNotes = !older.isEmpty
    }
}
```
