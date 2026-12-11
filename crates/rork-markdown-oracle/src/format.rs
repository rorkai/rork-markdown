pub const MAGIC: [u8; 4] = *b"RMDP";
pub const MAJOR_VERSION: u16 = 1;
pub const MINOR_VERSION: u16 = 0;
pub const HEADER_LENGTH: u32 = 48;
pub const SECTION_ENTRY_LENGTH: u32 = 16;
pub const RECORD_LENGTH: u32 = 36;
pub const DIAGNOSTIC_LENGTH: u32 = 16;
pub const MAX_ANCESTORS: u16 = 64;

pub const FLAG_FULL_REPLACEMENT: u32 = 1;
pub const FLAG_REPLACED_INPUT: u32 = 1 << 1;

pub const SECTION_OPERATIONS: u32 = 1;
pub const SECTION_RECORDS: u32 = 2;
pub const SECTION_STRINGS: u32 = 3;
pub const SECTION_DIAGNOSTICS: u32 = 4;

pub const OP_INSERT: u16 = 1;
pub const OP_REPLACE: u16 = 2;
pub const OP_UPDATE: u16 = 3;
pub const OP_REMOVE: u16 = 4;
pub const OP_PLAIN_TEXT: u16 = 5;

pub const INSERT_LENGTH: u32 = 32;
pub const REPLACE_LENGTH: u32 = 32;
pub const ANCESTOR_LENGTH: u32 = 12;
pub const UPDATE_LENGTH: u32 = 40;
pub const REMOVE_LENGTH: u32 = 16;
pub const PLAIN_TEXT_LENGTH: u32 = 8;

pub const DIAGNOSTIC_REPLACED_INPUT: u32 = 1;

pub const PARAGRAPH: u16 = 1;
pub const HEADING: u16 = 2;
pub const QUOTE: u16 = 3;
pub const LIST: u16 = 4;
pub const ITEM: u16 = 5;
pub const CODE: u16 = 6;
pub const MATH: u16 = 7;
pub const TABLE: u16 = 8;
pub const ROW: u16 = 9;
pub const CELL: u16 = 10;
pub const THEMATIC_BREAK: u16 = 11;
pub const HTML: u16 = 12;
pub const TEXT: u16 = 32;
pub const REPLACED: u16 = 33;
pub const EMPHASIS: u16 = 34;
pub const STRONG: u16 = 35;
pub const STRIKETHROUGH: u16 = 36;
pub const CODE_SPAN: u16 = 37;
pub const LINK: u16 = 38;
pub const IMAGE: u16 = 39;
pub const INLINE_MATH: u16 = 40;
pub const INLINE_HTML: u16 = 41;

/// Returns the name that the transcript uses for a kind, or `None` for a kind that version 1.0
/// does not define.
pub fn kind_name(kind: u16) -> Option<&'static str> {
    Some(match kind {
        PARAGRAPH => "paragraph",
        HEADING => "heading",
        QUOTE => "quote",
        LIST => "list",
        ITEM => "item",
        CODE => "code",
        MATH => "math",
        TABLE => "table",
        ROW => "row",
        CELL => "cell",
        THEMATIC_BREAK => "thematic-break",
        HTML => "html",
        TEXT => "text",
        REPLACED => "replaced",
        EMPHASIS => "emphasis",
        STRONG => "strong",
        STRIKETHROUGH => "strikethrough",
        CODE_SPAN => "code-span",
        LINK => "link",
        IMAGE => "image",
        INLINE_MATH => "inline-math",
        INLINE_HTML => "inline-html",
        _ => return None,
    })
}

pub fn is_segment(kind: u16) -> bool {
    matches!(kind, TEXT | REPLACED)
}

/// Returns how many string pool references the values of a kind hold, as pairs of an offset and a
/// length starting at value 0.
pub fn reference_count(kind: u16) -> usize {
    match kind {
        CODE | REPLACED => 1,
        LINK | IMAGE => 2,
        _ => 0,
    }
}

pub fn operation_length(opcode: u16, ancestors: u16) -> Option<u32> {
    Some(match opcode {
        OP_INSERT => INSERT_LENGTH,
        OP_REPLACE => REPLACE_LENGTH + ANCESTOR_LENGTH * u32::from(ancestors),
        OP_UPDATE => UPDATE_LENGTH,
        OP_REMOVE => REMOVE_LENGTH,
        OP_PLAIN_TEXT => PLAIN_TEXT_LENGTH,
        _ => return None,
    })
}
