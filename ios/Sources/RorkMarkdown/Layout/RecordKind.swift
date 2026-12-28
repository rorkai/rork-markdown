import CRorkMarkdown

/// The kind of a record, which says what the record is and how to read its flags and values.
///
/// `docs/PatchFormat.md` describes the kinds.
package struct RecordKind: RawRepresentable, Hashable, Sendable {
    package let rawValue: UInt16

    package init(rawValue: UInt16) {
        self.rawValue = rawValue
    }

    /// Creates the kind that a constant of the C interface names.
    private init(_ constant: Int32) {
        rawValue = UInt16(constant)
    }

    package static let paragraph = Self(RMD_RECORD_PARAGRAPH)
    package static let heading = Self(RMD_RECORD_HEADING)
    package static let quote = Self(RMD_RECORD_QUOTE)
    package static let list = Self(RMD_RECORD_LIST)
    package static let item = Self(RMD_RECORD_ITEM)
    package static let code = Self(RMD_RECORD_CODE)
    package static let math = Self(RMD_RECORD_MATH)
    package static let table = Self(RMD_RECORD_TABLE)
    package static let row = Self(RMD_RECORD_ROW)
    package static let cell = Self(RMD_RECORD_CELL)
    package static let thematicBreak = Self(RMD_RECORD_THEMATIC_BREAK)
    package static let html = Self(RMD_RECORD_HTML)
    package static let text = Self(RMD_RECORD_TEXT)
    package static let replaced = Self(RMD_RECORD_REPLACED)
    package static let emphasis = Self(RMD_RECORD_EMPHASIS)
    package static let strong = Self(RMD_RECORD_STRONG)
    package static let strikethrough = Self(RMD_RECORD_STRIKETHROUGH)
    package static let codeSpan = Self(RMD_RECORD_CODE_SPAN)
    package static let link = Self(RMD_RECORD_LINK)
    package static let image = Self(RMD_RECORD_IMAGE)
    package static let inlineMath = Self(RMD_RECORD_INLINE_MATH)
    package static let inlineHTML = Self(RMD_RECORD_INLINE_HTML)

    /// Whether a record of this kind is a segment, which holds text and has no children.
    package var isSegment: Bool {
        self == .text || self == .replaced
    }
}
