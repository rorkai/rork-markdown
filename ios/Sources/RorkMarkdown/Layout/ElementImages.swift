import CRorkMarkdown

/// The images of an element whose addresses have arrived.
struct ElementImages {
    /// The images by the positions of their records.
    private var images: [Int: MarkdownImage] = [:]

    /// The positions of the records by the offsets in the source text where the images start.
    private var positions: [UInt32: Int] = [:]

    /// Reads the images of an element.
    ///
    /// The time it takes grows with the element.
    init(of element: TextElement) {
        let records = element.records
        let alone = Self.imagesWithoutText(in: element)
        var link: (destination: String?, end: Int) = (nil, 0)
        var position = 0
        while position < records.count {
            let record = records[position]
            let next = min(records.count, position + record.step)
            switch record.kind {
            case .image:
                if !Self.waitsForAddress(record, in: element) {
                    let text = records.text(in: position..<next)
                    images[position] = MarkdownImage(
                        source: records.string(of: record),
                        title: Self.nonempty(element.string(at: record.values[1])),
                        alternativeText: text.lines.joined(separator: " "),
                        linkDestination: position < link.end ? link.destination : nil,
                        isAlone: alone.contains(position)
                    )
                    positions[record.start] = position
                }
                position = next
                continue
            case .link:
                link = (Self.nonempty(records.string(of: record)), next)
            default:
                break
            }
            position += 1
        }
    }

    /// The image whose record is at a position, or `nil` while its address has not arrived.
    subscript(position: Int) -> MarkdownImage? {
        images[position]
    }

    /// The image that starts at an offset in the source text, or `nil` if none does.
    subscript(startingAt offset: UInt32) -> MarkdownImage? {
        positions[offset].flatMap { images[$0] }
    }

    /// Returns the positions of the images that share their lines with no text.
    private static func imagesWithoutText(in element: TextElement) -> Set<Int> {
        let capacity = element.records.reduce(0) { $0 + ($1.kind == .image ? 1 : 0) }
        guard capacity > 0 else {
            return []
        }
        let positions = element.withPointer { element in
            [UInt32](unsafeUninitializedCapacity: capacity) { buffer, count in
                _ = rmd_text_element_images_without_text(
                    element,
                    buffer.baseAddress,
                    buffer.count,
                    &count
                )
                count = min(count, buffer.count)
            }
        }
        return Set(positions.map { Int($0) })
    }

    /// Returns whether the address of an image is still arriving.
    ///
    /// The record of such an image ends with the parenthesis that opens the address.
    private static func waitsForAddress(_ image: ElementRecord, in element: TextElement) -> Bool {
        element.codeUnit(before: image.end) == 0x28
    }

    private static func nonempty(_ text: String) -> String? {
        text.isEmpty ? nil : text
    }
}
