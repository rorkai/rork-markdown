/// The images of a paragraph or a heading whose addresses have arrived.
struct ParagraphImages {
    /// The images by the positions of their records.
    private var images: [Int: MarkdownImage] = [:]

    /// The images that share their lines with no text, in no order.
    var withoutText: [MarkdownImage] {
        images.values.filter(\.isAlone)
    }

    /// Creates the images of a paragraph without any.
    init() {}

    /// Reads the images of a paragraph.
    ///
    /// The time it takes grows with the paragraph.
    ///
    /// - Parameters:
    ///   - paragraph: The position of the paragraph or the heading in `records`.
    ///   - records: The records of a block.
    ///   - source: The source that the ranges of the records count in.
    init(under paragraph: Int, in records: [PatchRecord], source: SourceSpan) {
        let end = min(records.count, paragraph + Int(records[paragraph].size))
        guard records[paragraph..<end].contains(where: { $0.kind == .image }) else {
            return
        }
        var link: (destination: String?, end: Int) = (nil, 0)
        var line = Line()
        var position = paragraph + 1
        while position < end {
            let record = records[position]
            let next = min(end, position + max(1, Int(record.size)))
            switch record.kind {
            case .image:
                if !Self.waitsForAddress(record, in: source) {
                    line.images.append(position)
                    let text = source.text(of: records[position..<next])
                    images[position] = MarkdownImage(
                        source: record.strings.first ?? "",
                        title: record.strings.dropFirst().first.flatMap(Self.nonempty),
                        alternativeText: BlockText.lines(of: text).joined(separator: " "),
                        linkDestination: position < link.end ? link.destination : nil,
                        isAlone: false
                    )
                }
                position = next
                continue
            case .link:
                link = (record.strings.first.flatMap(Self.nonempty), next)
            default:
                for scalar in source.text(of: records[position...position]).unicodeScalars {
                    if BlockText.breaksLine(scalar) {
                        finish(&line)
                    } else if !scalar.properties.isWhitespace {
                        line.hasText = true
                    }
                }
            }
            position += 1
        }
        finish(&line)
    }

    /// The image whose record is at a position, or `nil` while its address has not arrived.
    subscript(position: Int) -> MarkdownImage? {
        images[position]
    }

    /// The positions of the images on a line, and whether text lies between or beside them.
    private struct Line {
        var images: [Int] = []
        var hasText = false
    }

    private mutating func finish(_ line: inout Line) {
        if !line.hasText {
            for position in line.images {
                images[position]?.isAlone = true
            }
        }
        line = Line()
    }

    /// Returns whether the address of an image is still arriving.
    ///
    /// The record of such an image ends with the parenthesis that opens the address.
    private static func waitsForAddress(_ image: PatchRecord, in source: SourceSpan) -> Bool {
        source.unit(before: image.end) == 0x28
    }

    private static func nonempty(_ text: String) -> String? {
        text.isEmpty ? nil : text
    }
}
