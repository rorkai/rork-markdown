# Showing Texts in One Scroll View with SwiftUI

Show a list of texts and views, change it with animations, and let people select across all of it.

## Overview

This view shows notes, some of them with a photo. A new note opens at the end, and a tap on a box checks
the task in its text.

```swift
import RorkMarkdown
import RorkMarkdownScrollView
import SwiftUI

struct Note: Identifiable {
    let id = UUID()
    var text: String
    var isComplete = true
    var photo: URL?
}

struct NotesView: View {
    @State private var notes: [Note] = []
    @State private var position = ScrollPosition()

    var body: some View {
        MarkdownScroll(position: $position, opensAtEnd: true) {
            for note in notes {
                section(for: note)
            }
        }
        .taskAction { task, id in
            if let index = notes.firstIndex(where: { $0.id == id as? UUID }) {
                task.toggle(in: &notes[index].text)
            }
        }
        .safeAreaInset(edge: .bottom) {
            Button("Add") { add(Note(text: "- [ ] Milk")) }
        }
    }

    private func section(for note: Note) -> MarkdownScrollView.Section {
        var section = MarkdownScrollView.Section(id: note.id) {
            MarkdownScrollView.Item(id: note.id, markdown: note.text, isComplete: note.isComplete)
            if let photo = note.photo {
                MarkdownScrollView.Item(id: "photo \(note.id)", estimatedHeight: 200) {
                    AsyncImage(url: photo)
                }
            }
        }
        section.margins = .init(top: 8, leading: 16, bottom: 8, trailing: 16)
        return section
    }

    private func add(_ note: Note) {
        withAnimation {
            notes.append(note)
            position.scrollTo(edge: .bottom)
        }
    }
}
```

Each section and each item needs an id of its own. The ids can have different types, so an action casts
the id that it gets, as `taskAction` does above. If an id comes twice, the view shows only the first one
and logs a warning.

The texts take the font, the styles and `openURL` from the environment of the view, as a `Markdown` view
does.

### Change the list

Change your data, and the view finds out what is new by the ids. In `withAnimation`, new items open,
items that are gone close, and the others move to their new places. Without it, everything is there at
once. The reader keeps their text in both cases.

For text that still streams in, pass the whole text so far and set `isComplete` at the end. The view
reads only what is new.

```swift
func addNote(from pieces: some AsyncSequence<String, any Error>) async throws {
    let note = Note(text: "", isComplete: false)
    add(note)
    defer {
        update(note.id) { $0.isComplete = true }
    }
    for try await piece in pieces {
        update(note.id) { $0.text += piece }
    }
}

private func update(_ id: UUID, _ change: (inout Note) -> Void) {
    if let index = notes.firstIndex(where: { $0.id == id }) {
        change(&notes[index])
    }
}
```

### Go to the end or to an item

`position.scrollTo(edge: .bottom)` shows the end with all margins below it. The reader then follows the
text that grows there, until they scroll up or select text. Leave the call out for an item that the
reader didn't add, such as a note from another person, so that it doesn't interrupt someone who reads
further up.

`position.scrollTo(id: note.id)` puts an item at the top, such as the one that a search found. The content
glides there if the call is in `withAnimation`.

### Keep the last item above a text field

Put the field into a `safeAreaInset`. The content ends above it, and a reader at the end stays there when
the keyboard opens or closes. Any other reader keeps the text at the top of the screen.

```swift
MarkdownScroll(opensAtEnd: true) {
    for note in notes {
        section(for: note)
    }
}
.scrollDismissesKeyboard(.interactively)
.safeAreaInset(edge: .bottom) {
    TextField("Add a note", text: $draft)
        .textFieldStyle(.roundedBorder)
        .padding(8)
        .background(.bar)
}
```

### Load older items

The view makes a view of your app once it is less than a screen away. A `task` on the first item runs
then, so it can load what comes before. The reader keeps their text when it arrives.

```swift
MarkdownScroll(opensAtEnd: true) {
    if hasOlderNotes {
        MarkdownScrollView.Section(id: "older") {
            MarkdownScrollView.Item(id: "older") {
                ProgressView().task(id: notes.first?.id) { await loadOlderNotes() }
            }
        }
    }
    for note in notes {
        section(for: note)
    }
}
```

### Open and close a row

A row that opens is a section with a title and, while it is open, a second item for its body. Set
``SwiftUICore/Transaction/markdownScrollAnchor`` to the id of the title. The title then stays under the
finger, and the rows below it move.

```swift
private func section(for step: Step) -> MarkdownScrollView.Section {
    MarkdownScrollView.Section(id: step.id) {
        MarkdownScrollView.Item(id: step.id) {
            Button(step.title) { toggle(step) }
                .accessibilityValue(step.isOpen ? "Expanded" : "Collapsed")
        }
        if step.isOpen {
            MarkdownScrollView.Item(id: "body \(step.id)", markdown: step.text)
        }
    }
}

private func toggle(_ step: Step) {
    var transaction = Transaction(animation: .default)
    transaction.markdownScrollAnchor = step.id
    withTransaction(transaction) {
        step.isOpen.toggle()
    }
}
```

VoiceOver reads the value of the title, so a person hears whether the row is open.

### Put items on a background

The items of a section share its margins, its width and its background. With
``MarkdownScrollView/Section/hugsContent``, the background is only as wide as the text needs, as around a
short note at the trailing side.

```swift
var section = MarkdownScrollView.Section(id: note.id) {
    MarkdownScrollView.Item(id: note.id, markdown: note.text, margins: padding)
}
section.margins = .init(top: 8, leading: 64, bottom: 8, trailing: 16)
section.alignment = .trailing
section.hugsContent = true
return section.background(.yellow.opacity(0.2), in: RoundedRectangle(cornerRadius: 12))
```

### Show views of your app

A view gets the width of its section and takes the height that it needs. The scroll view lets go of it
once it is more than a screen away. Keep what has to last in your data, and not in its `@State`.

Give the item a `text` if the view stands for something that belongs into a copy, such as the address below
a map. A selection then includes the view and highlights it.
