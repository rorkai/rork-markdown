/// A heading in a text, whose level VoiceOver reads.
package struct HeadingSpan: Equatable, Sendable {
    /// The UTF-16 range of the heading in the text.
    package var range: Range<Int>

    /// The level of the heading, from 1 to 6.
    package var level: Int
}

/// The place where the text of another list item starts, or where text goes on after a list.
package struct ListItemStart: Equatable, Sendable {
    /// The UTF-16 offset in the text of the first paragraph, which starts with the item's marker.
    package var location: Int

    /// The number of lists around the item, or `nil` for text that goes on after a list.
    package var level: Int?
}

/// The part of a quote that a text holds, which VoiceOver reads apart from the text around it.
package struct QuotedText: Equatable, Sendable {
    /// The UTF-16 range of the part in the text.
    package var range: Range<Int>

    /// Whether the quote starts here and not above a card that splits it.
    package var isStart: Bool
}

/// The box of a task in a list, as a copy of the text needs it.
package struct TaskBoxSpan: Equatable, Sendable {
    /// The UTF-16 offset in the text of the tab that holds the box's place.
    package var location: Int

    package var isChecked: Bool

    /// The UTF-16 offset in the reply's source where the task's marker starts, such as `[ ]`.
    package var markerStart: Int

    /// Returns the character that stands for a box in a copy, where other items have their bullet
    /// or number.
    static func character(isChecked: Bool) -> String { isChecked ? "\u{2611}" : "\u{2610}" }
}

/// The box that takes the place of an image, which the text holds as a U+FFFC.
struct AttachmentSpan {
    /// The UTF-16 offset in the text of the attachment's U+FFFC.
    var location: Int

    /// The offset of the image's `!` in the reply's source, in UTF-16 code units.
    var identity: UInt32

    var image: MarkdownImage

    /// The renderer that gave the box its size.
    var renderer: ImageRenderer
}
