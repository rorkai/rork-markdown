use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::hash::{BuildHasher, RandomState};

use crate::memory;

/// The kind of a record, with the numbers that patch format 1.0 gives them.
///
/// The flags and values that a kind uses are the ones `docs/PatchFormat.md` lists. A kind that
/// references strings keeps string ids from [`Strings`] in its values instead of offsets into a
/// string pool. Value 0 holds the id of its first string and value 1 the id of its second, and
/// every value it does not use is 0. The writer turns the ids into offsets when it writes a patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum RecordKind {
    /// A paragraph.
    Paragraph = 1,
    /// A heading. Flag bit 0 marks a setext heading, and value 0 is the level from 1 to 6.
    Heading = 2,
    /// A block quote.
    Quote = 3,
    /// A list. Flag bit 0 marks an ordered list and bit 1 a loose one. Value 0 is the start
    /// number of an ordered list and value 1 the ASCII code of its delimiter.
    List = 4,
    /// A list item. Flag bit 0 marks a task and bit 1 a checked task. Value 0 is the offset in
    /// UTF-16 code units from the start of the source where the marker of a task starts, such as
    /// `[ ]`.
    Item = 5,
    /// A code block. Flag bit 0 marks a fenced block, and its string is the info string.
    Code = 6,
    /// A display math block.
    Math = 7,
    /// A table. Value 0 is the number of columns.
    Table = 8,
    /// A table row. Flag bit 0 marks the header row.
    Row = 9,
    /// A table cell. Value 0 is the alignment, which is 0 for none, 1 for left, 2 for center and
    /// 3 for right.
    Cell = 10,
    /// A thematic break, which has no children.
    ThematicBreak = 11,
    /// A raw HTML block, which holds one segment for each line.
    Html = 12,
    /// A segment that shows its source range unchanged.
    Text = 32,
    /// A segment that shows its string instead of its source range.
    Replaced = 33,
    /// Emphasis.
    Emphasis = 34,
    /// Strong emphasis.
    Strong = 35,
    /// Strikethrough.
    Strikethrough = 36,
    /// A code span.
    CodeSpan = 37,
    /// A link. Flag bit 0 marks an autolink. Its strings are the destination and the title.
    Link = 38,
    /// An image. Its strings are the destination and the title.
    Image = 39,
    /// Inline math.
    InlineMath = 40,
    /// An inline HTML tag, which holds the segments of the tag.
    InlineHtml = 41,
}

impl RecordKind {
    /// Returns whether records of this kind are segments, which hold text and have no children.
    #[must_use]
    pub fn is_segment(self) -> bool {
        matches!(self, Self::Text | Self::Replaced)
    }

    /// Returns how many strings a record of this kind references, from 0 to 2.
    #[must_use]
    pub fn string_count(self) -> usize {
        match self {
            Self::Code | Self::Replaced => 1,
            Self::Link | Self::Image => 2,
            _ => 0,
        }
    }
}

impl From<RecordKind> for u16 {
    fn from(kind: RecordKind) -> Self {
        kind as Self
    }
}

impl TryFrom<u16> for RecordKind {
    type Error = InvalidRecordKind;

    /// Returns the kind that patch format 1.0 gives the number `value`.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRecordKind`] for a number that patch format 1.0 gives no kind, such as 0
    /// or 13, since the block kinds end at 12 and the inline kinds start at 32.
    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Ok(match value {
            1 => Self::Paragraph,
            2 => Self::Heading,
            3 => Self::Quote,
            4 => Self::List,
            5 => Self::Item,
            6 => Self::Code,
            7 => Self::Math,
            8 => Self::Table,
            9 => Self::Row,
            10 => Self::Cell,
            11 => Self::ThematicBreak,
            12 => Self::Html,
            32 => Self::Text,
            33 => Self::Replaced,
            34 => Self::Emphasis,
            35 => Self::Strong,
            36 => Self::Strikethrough,
            37 => Self::CodeSpan,
            38 => Self::Link,
            39 => Self::Image,
            40 => Self::InlineMath,
            41 => Self::InlineHtml,
            _ => return Err(InvalidRecordKind { value }),
        })
    }
}

/// The error for a number that patch format 1.0 gives no [`RecordKind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InvalidRecordKind {
    value: u16,
}

impl fmt::Display for InvalidRecordKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "patch format 1.0 has no record kind {}",
            self.value
        )
    }
}

impl Error for InvalidRecordKind {}

/// One node of a block's tree, laid out as patch format 1.0 lays out a record.
///
/// Offsets count UTF-16 code units from the start of the document, and a range runs from `start` up
/// to but not including `end`. `size` counts the record and all of its descendants, so it is at
/// least 1, and `depth` is 0 for a block's root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Record {
    /// The kind of the record.
    pub kind: RecordKind,
    /// Flags whose meaning depends on the kind.
    pub flags: u16,
    /// The depth below the block's root, at most 63.
    pub depth: u16,
    /// The number of records in the subtree that this record starts.
    pub size: u32,
    /// The start of the source range in UTF-16 code units.
    pub start: u32,
    /// The end of the source range in UTF-16 code units, which the range does not include.
    pub end: u32,
    /// Values whose meaning depends on the kind, as a patch carries them, except that a reference
    /// to a string is the string's id at value 0 or 1 in place of an offset and a length.
    ///
    /// Value 2 of a `text` or `replaced` segment is the width of the text that the segment shows,
    /// in half ems. Value 3 of a `text` segment is the number of line endings in its text, with a
    /// CRLF as one. The parser sets both before each patch.
    pub values: [u32; 4],
}

/// One top-level block of the document.
///
/// `records` holds the block's tree in preorder, so the root comes first. A block always has a
/// root.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    /// The id of the block, which is never 0 and stays the same while the block lives.
    pub id: u64,
    /// The records of the block in preorder.
    pub records: Vec<Record>,
}

/// The strings that records reference, each stored once.
///
/// An id stays valid for as long as the table lives, and two ids are equal exactly when their
/// strings are equal. Id 0 is the empty string.
///
/// The table keeps every string until the generation ends, because the writer's model can still
/// reference an id that the current document no longer uses. A caller therefore interns a string
/// only once it is final, such as a link destination after the link closes. Interning each
/// prefix of a string that streams in would keep every prefix, which takes memory that grows
/// with the square of the string's length.
#[derive(Clone, Debug)]
pub struct Strings {
    texts: Vec<Box<str>>,
    /// After indexing, the latest id for each hash. A key is the hash and not the string, so
    /// that growing the map never hashes an earlier string again.
    latest: HashMap<u64, u32>,
    /// Once indexed, the previous id with the same hash for each string, if any.
    earlier: Vec<Option<u32>>,
    hasher: RandomState,
}

impl Document {
    /// Returns the bytes that the blocks, their records and the strings reserve on the heap.
    pub(crate) fn memory(&self) -> usize {
        memory::blocks(&self.blocks) + self.strings.memory()
    }
}

impl Strings {
    /// Returns the bytes that the table reserves on the heap, with the text of each string.
    pub(crate) fn memory(&self) -> usize {
        memory::reserved(&self.texts)
            + self.texts.iter().map(|text| text.len()).sum::<usize>()
            + self.latest.capacity() * size_of::<(u64, u32)>()
            + memory::reserved(&self.earlier)
    }

    /// Creates a table that holds only the empty string.
    #[must_use]
    pub fn new() -> Self {
        Self {
            texts: Vec::new(),
            latest: HashMap::new(),
            earlier: Vec::new(),
            hasher: RandomState::new(),
        }
    }

    /// Returns the id of a string, adding the string first if the table does not hold it.
    pub fn intern(&mut self, text: &str) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let id = u32::try_from(self.texts.len() + 1).unwrap_or(u32::MAX);
        if self.latest.is_empty() {
            for (known, entry) in (1..).zip(&self.texts) {
                if entry.as_ref() == text {
                    return known;
                }
            }
            if self.texts.len() < 4 {
                self.texts.push(Box::from(text));
                return id;
            }
            for (known, entry) in (1..).zip(&self.texts) {
                let hash = self.hasher.hash_one(entry);
                self.earlier.push(self.latest.insert(hash, known));
            }
        }
        let hash = self.hasher.hash_one(text);
        let mut candidate = self.latest.get(&hash).copied();
        while let Some(id) = candidate {
            if self.get(id) == Some(text) {
                return id;
            }
            candidate = Self::index(id)
                .and_then(|index| self.earlier.get(index))
                .copied()
                .flatten();
        }
        self.earlier.push(self.latest.insert(hash, id));
        self.texts.push(Box::from(text));
        id
    }

    /// Returns the string with an id, or `None` for an id that the table never gave.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<&str> {
        if id == 0 {
            return Some("");
        }
        Self::index(id)
            .and_then(|index| self.texts.get(index))
            .map(AsRef::as_ref)
    }

    fn index(id: u32) -> Option<usize> {
        usize::try_from(id.checked_sub(1)?).ok()
    }
}

impl Default for Strings {
    fn default() -> Self {
        Self::new()
    }
}

/// The model of a Markdown document that a [`Writer`](crate::Writer) describes to the platform.
///
/// A writer relies on every document it gets to keep these rules, which `docs/PatchFormat.md`
/// sets for the model.
///
/// - Blocks follow one another in source order without overlapping, and each id appears once.
/// - Each record's size counts its whole subtree, and each child sits one level below its parent.
/// - A child's range lies inside its parent's, and siblings follow one another in order.
/// - Segments have no children, and no record sits more than 63 levels below its block's root.
/// - Every range lies inside the source and splits no surrogate pair.
/// - A full replacement that holds the document, and any patch that turns a model into it, takes
///   less than the 4 GiB that a patch header can count.
///
/// When `plain_text_from` holds an offset, every block ends at or before it, and the platform
/// shows the source from there on as plain text.
#[derive(Clone, Debug, Default)]
pub struct Document {
    /// The blocks in source order.
    pub blocks: Vec<Block>,
    /// The UTF-16 offset from which the document shows as plain text, if any.
    pub plain_text_from: Option<u32>,
    /// The strings that the records reference.
    pub strings: Strings,
}

#[cfg(test)]
mod tests {
    use super::RecordKind;

    #[test]
    fn each_record_kind_converts_from_its_own_number_only() {
        let mut kinds = 0;
        for value in 0..=u16::MAX {
            if let Ok(kind) = RecordKind::try_from(value) {
                assert_eq!(u16::from(kind), value);
                kinds += 1;
            }
        }
        assert_eq!(kinds, 22);
    }
}
