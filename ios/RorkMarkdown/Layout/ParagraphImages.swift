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
    ///   - records: The records of an element or of a table cell.
    init(under paragraph: Int, in records: ElementRecords) {
        let end = min(records.count, paragraph + Int(records[paragraph].size))
        guard records[paragraph..<end].contains(where: { $0.kind == .image }) else {
            return
        }
        var link: (destination: String?, end: Int) = (nil, 0)
        var line = Line()
        var position = paragraph + 1
        while position < end {
            let record = records[position]
            let next = min(end, position + record.step)
            switch record.kind {
            case .image:
                if !Self.waitsForAddress(record, in: records.element) {
                    line.images.append(position)
                    let text = records.text(in: position..<next)
                    images[position] = MarkdownImage(
                        source: records.string(of: record),
                        title: Self.nonempty(records.element.string(at: record.values[1])),
                        alternativeText: text.lines.joined(separator: " "),
                        linkDestination: position < link.end ? link.destination : nil,
                        isAlone: false
                    )
                }
                position = next
                continue
            case .link:
                link = (Self.nonempty(records.string(of: record)), next)
            default:
                for scalar in records.text(of: record).unicodeScalars {
                    if Self.breaksLine(scalar) {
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
    private static func waitsForAddress(_ image: ElementRecord, in element: TextElement) -> Bool {
        element.codeUnit(before: image.end) == 0x28
    }

    private static func breaksLine(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar {
        case "\n", "\r", "\u{85}", "\u{2029}": true
        default: false
        }
    }

    private static func nonempty(_ text: String) -> String? {
        text.isEmpty ? nil : text
    }
}
