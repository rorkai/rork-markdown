/// A check from the patch format specification that a patch failed.
///
/// Each variant is the check that `docs/PatchFormat.md` names by [`code`](Self::code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The buffer is shorter than a header.
    Truncated,
    /// The magic number is wrong.
    Magic,
    /// The major version is not 1.
    MajorVersion,
    /// The header length is under 48 or past the end of the buffer.
    HeaderLength,
    /// The patch length differs from the length of the buffer.
    PatchLength,
    /// The patch's generation is newer than the live generation.
    Generation,
    /// An ordinary patch's new revision is not after its base revision.
    Revision,
    /// The section table does not fit between the header and the end of the patch.
    SectionTable,
    /// A section starts before the end of the section table or ends past the end of the patch.
    SectionBounds,
    /// Two sections overlap.
    SectionOverlap,
    /// A known kind of section appears twice.
    DuplicateSection,
    /// The length of the records section is not a multiple of 36.
    Records,
    /// The length of the diagnostics section is not a multiple of 16.
    Diagnostics,
    /// An opcode is unknown, or a full replacement holds an operation it may not hold.
    Opcode,
    /// An operation follows a Plain text from here.
    PlainTextPosition,
    /// A Replace has no ancestors or more than 64.
    AncestorCount,
    /// An operation does not fit in the operations section.
    OperationBounds,
    /// The records that an operation names reach past the records section, or an Insert names none.
    RecordReference,
    /// A subtree size is 0 or reaches past the operation's records, or a segment has children.
    Subtree,
    /// A depth does not match the place of its record in the tree.
    Depth,
    /// A range ends before it starts or does not nest among its parent and siblings.
    Range,
    /// A string reference reaches past the string pool.
    StringReference,
    /// A string reference covers bytes that are not valid UTF-8.
    Utf8,
    /// An operation names a block that does not exist.
    MissingBlock,
    /// An Insert uses the id 0 or the id of a block that exists.
    DuplicateBlock,
    /// A Replace or an Update names an index outside its block, or a Replace starts at index 0.
    RecordIndex,
    /// An Update gives a segment's kind to a record with children, or a Replace's parent is a
    /// segment.
    Segment,
    /// The ancestor entries of a Replace do not match the block around its run.
    Ancestor,
    /// A range ends past the end of the source or splits a surrogate pair.
    SourceRange,
    /// A Plain text from here starts where the model does not allow it.
    PlainTextOffset,
}

impl Failure {
    /// Returns the name that the specification and the transcript use for the check.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Truncated => "truncated",
            Self::Magic => "magic",
            Self::MajorVersion => "major-version",
            Self::HeaderLength => "header-length",
            Self::PatchLength => "patch-length",
            Self::Generation => "generation",
            Self::Revision => "revision",
            Self::SectionTable => "section-table",
            Self::SectionBounds => "section-bounds",
            Self::SectionOverlap => "section-overlap",
            Self::DuplicateSection => "duplicate-section",
            Self::Records => "records",
            Self::Diagnostics => "diagnostics",
            Self::Opcode => "opcode",
            Self::PlainTextPosition => "plain-text-position",
            Self::AncestorCount => "ancestor-count",
            Self::OperationBounds => "operation-bounds",
            Self::RecordReference => "record-reference",
            Self::Subtree => "subtree",
            Self::Depth => "depth",
            Self::Range => "range",
            Self::StringReference => "string-reference",
            Self::Utf8 => "utf8",
            Self::MissingBlock => "missing-block",
            Self::DuplicateBlock => "duplicate-block",
            Self::RecordIndex => "record-index",
            Self::Segment => "segment",
            Self::Ancestor => "ancestor",
            Self::SourceRange => "source-range",
            Self::PlainTextOffset => "plain-text-offset",
        }
    }
}
