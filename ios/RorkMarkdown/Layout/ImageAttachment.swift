package import CoreGraphics
package import Foundation

/// An image in the text of a fragment, in whose box the view of a renderer shows.
package struct ImageAttachment: Sendable {
    /// The UTF-16 offset of the U+FFFC in ``LayoutFragment/text`` that stands for the image.
    package var offset: Int

    /// The offset of the image's `!` in the source text, in UTF-16 code units.
    package var identity: UInt32

    package var image: MarkdownImage

    /// The renderer that gave the box its size and draws the image in it.
    package var renderer: ImageRenderer

    /// The box in the fragment's coordinates.
    package var frame: CGRect

    /// About how many bytes of memory the image's strings and its place keep.
    package var retainedBytes: Int {
        MemoryLayout<Self>.stride + image.source.utf8.count + image.alternativeText.utf8.count
            + (image.title?.utf8.count ?? 0) + (image.linkDestination?.utf8.count ?? 0)
    }
}

extension [ImageAttachment] {
    /// Returns the images in a range of the fragment's text.
    ///
    /// The images are those of one fragment in the order of its text.
    package func within(_ range: Range<Int>) -> ArraySlice<ImageAttachment> {
        let first = partitioningIndex { $0.offset >= range.lowerBound }
        return self[first...].prefix { $0.offset < range.upperBound }
    }

    /// Returns a range of the fragment's text with the alternative text of each image in its place.
    ///
    /// - Parameters:
    ///   - range: UTF-16 offsets of the fragment's text.
    ///   - characters: The fragment's text.
    /// - Returns: The text without the U+FFFC of an image.
    package func describedText(in range: Range<Int>, of characters: NSString) -> String {
        guard !isEmpty else {
            return characters.substring(with: NSRange(range))
        }
        var text = ""
        var end = range.lowerBound
        for image in within(range) {
            text += characters.substring(with: NSRange(end..<image.offset))
            text += image.image.alternativeText
            end = image.offset + 1
        }
        return text + characters.substring(with: NSRange(end..<range.upperBound))
    }
}
