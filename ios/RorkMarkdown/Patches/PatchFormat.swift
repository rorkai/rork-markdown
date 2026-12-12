/// The lengths and fixed values of patch format 1.0, which `docs/PatchFormat.md` defines.
///
/// Every length counts bytes.
package enum PatchFormat {
    /// The magic number at the start of every patch, which is the bytes `RMDP`.
    package static let magic: [UInt8] = [0x52, 0x4D, 0x44, 0x50]

    /// The only major version that this reader knows.
    package static let majorVersion: UInt16 = 1

    /// The length of a version 1.0 header, which is also the shortest header a reader accepts.
    package static let headerLength = 48

    /// The length of one entry of the section table.
    package static let sectionEntryLength = 16

    /// The length of one record in the records section.
    package static let recordLength = 36

    /// The length of one entry of the diagnostics section.
    package static let diagnosticLength = 16

    /// The length of a Replace before its ancestor entries.
    package static let replaceLength = 32

    /// The length of one ancestor entry of a Replace.
    package static let ancestorEntryLength = 12

    /// The most ancestor entries that one Replace holds.
    package static let maximumAncestorCount = 64
}

/// The 2-byte code at the start of each operation, which decides the operation's layout.
package enum PatchOpcode: UInt16, Sendable {
    case insert = 1
    case replace = 2
    case update = 3
    case remove = 4
    case plainTextFromHere = 5

    /// Returns the length in bytes of an operation with this opcode.
    ///
    /// - Parameter ancestorCount: The number of ancestor entries, which only a Replace holds.
    /// - Returns: The length, which for a Replace includes its ancestor entries.
    package func length(ancestorCount: Int) -> Int {
        switch self {
        case .insert:
            32
        case .replace:
            PatchFormat.replaceLength + PatchFormat.ancestorEntryLength * ancestorCount
        case .update:
            40
        case .remove:
            16
        case .plainTextFromHere:
            8
        }
    }
}

/// The kind of a record, which says what the record is and how to read its flags and values.
///
/// A kind that version 1.0 does not define stays in the model unchanged, because a later Update
/// can give the record a known kind.
package struct RecordKind: RawRepresentable, Hashable, Sendable {
    package let rawValue: UInt16

    package init(rawValue: UInt16) {
        self.rawValue = rawValue
    }

    package static let paragraph = Self(rawValue: 1)
    package static let heading = Self(rawValue: 2)
    package static let quote = Self(rawValue: 3)
    package static let list = Self(rawValue: 4)
    package static let item = Self(rawValue: 5)
    package static let code = Self(rawValue: 6)
    package static let math = Self(rawValue: 7)
    package static let table = Self(rawValue: 8)
    package static let row = Self(rawValue: 9)
    package static let cell = Self(rawValue: 10)
    package static let thematicBreak = Self(rawValue: 11)
    package static let html = Self(rawValue: 12)
    package static let text = Self(rawValue: 32)
    package static let replaced = Self(rawValue: 33)
    package static let emphasis = Self(rawValue: 34)
    package static let strong = Self(rawValue: 35)
    package static let strikethrough = Self(rawValue: 36)
    package static let codeSpan = Self(rawValue: 37)
    package static let link = Self(rawValue: 38)
    package static let image = Self(rawValue: 39)
    package static let inlineMath = Self(rawValue: 40)
    package static let inlineHTML = Self(rawValue: 41)

    /// The name that the specification and the fixture transcripts use for the kind, or `nil` for
    /// a kind that version 1.0 does not define.
    package var name: String? {
        switch self {
        case .paragraph: "paragraph"
        case .heading: "heading"
        case .quote: "quote"
        case .list: "list"
        case .item: "item"
        case .code: "code"
        case .math: "math"
        case .table: "table"
        case .row: "row"
        case .cell: "cell"
        case .thematicBreak: "thematic-break"
        case .html: "html"
        case .text: "text"
        case .replaced: "replaced"
        case .emphasis: "emphasis"
        case .strong: "strong"
        case .strikethrough: "strikethrough"
        case .codeSpan: "code-span"
        case .link: "link"
        case .image: "image"
        case .inlineMath: "inline-math"
        case .inlineHTML: "inline-html"
        default: nil
        }
    }

    /// Whether a record of this kind is a segment, which holds text and has no children.
    package var isSegment: Bool {
        self == .text || self == .replaced
    }

    /// The number of string pool references that the record's values hold.
    ///
    /// Each reference is a pair of values, an offset and a length in bytes, starting at value 0.
    package var referenceCount: Int {
        switch self {
        case .code, .replaced: 1
        case .link, .image: 2
        default: 0
        }
    }
}
