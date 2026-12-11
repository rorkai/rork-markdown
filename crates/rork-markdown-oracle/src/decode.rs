use crate::failure::Failure;
use crate::format::{
    self, ANCESTOR_LENGTH, DIAGNOSTIC_LENGTH, FLAG_FULL_REPLACEMENT, FLAG_REPLACED_INPUT,
    HEADER_LENGTH, MAGIC, MAJOR_VERSION, MAX_ANCESTORS, OP_INSERT, OP_PLAIN_TEXT, OP_REMOVE,
    OP_REPLACE, OP_UPDATE, RECORD_LENGTH, SECTION_DIAGNOSTICS, SECTION_ENTRY_LENGTH,
    SECTION_OPERATIONS, SECTION_RECORDS, SECTION_STRINGS,
};

#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub flags: u32,
    pub generation: u64,
    pub base_revision: u64,
    pub new_revision: u64,
    length: u32,
    section_count: u32,
}

impl Header {
    pub fn is_full_replacement(self) -> bool {
        self.flags & FLAG_FULL_REPLACEMENT != 0
    }

    pub fn replaced_input(self) -> bool {
        self.flags & FLAG_REPLACED_INPUT != 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub kind: u16,
    pub flags: u16,
    pub depth: u16,
    pub size: u32,
    pub start: u32,
    pub end: u32,
    pub values: [u32; 4],
    /// The strings that the values reference, in the order of the values.
    pub strings: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Ancestor {
    pub index: u32,
    pub size: u32,
    pub end: u32,
}

#[derive(Clone, Debug)]
pub enum Operation {
    Insert {
        block: u64,
        after: u64,
        records: Vec<Record>,
    },
    Replace {
        block: u64,
        start: u32,
        removed: u32,
        records: Vec<Record>,
        ancestors: Vec<Ancestor>,
    },
    Update {
        block: u64,
        index: u32,
        kind: u16,
        flags: u16,
        values: [u32; 4],
        strings: Vec<String>,
    },
    Remove {
        block: u64,
    },
    PlainText {
        offset: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Diagnostic {
    pub code: u32,
    pub value: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub operations: Vec<Operation>,
    pub diagnostics: Vec<Diagnostic>,
}

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn array<const N: usize>(&self, offset: u64) -> Option<[u8; N]> {
        let start = usize::try_from(offset).ok()?;
        self.0.get(start..start.checked_add(N)?)?.try_into().ok()
    }

    fn u16(&self, offset: u64) -> Option<u16> {
        self.array(offset).map(u16::from_le_bytes)
    }

    fn u32(&self, offset: u64) -> Option<u32> {
        self.array(offset).map(u32::from_le_bytes)
    }

    fn u64(&self, offset: u64) -> Option<u64> {
        self.array(offset).map(u64::from_le_bytes)
    }

    fn values(&self, offset: u64) -> Option<[u32; 4]> {
        Some([
            self.u32(offset)?,
            self.u32(offset + 4)?,
            self.u32(offset + 8)?,
            self.u32(offset + 12)?,
        ])
    }
}

fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

/// Runs the header checks and returns the header.
pub fn header(patch: &[u8]) -> Result<Header, Failure> {
    let bytes = Bytes(patch);
    let field = |value: Option<u32>| value.ok_or(Failure::Truncated);
    if length(patch) < u64::from(HEADER_LENGTH) {
        return Err(Failure::Truncated);
    }
    if bytes.array::<4>(0) != Some(MAGIC) {
        return Err(Failure::Magic);
    }
    if bytes.u16(4) != Some(MAJOR_VERSION) {
        return Err(Failure::MajorVersion);
    }
    let header_length = field(bytes.u32(8))?;
    if header_length < HEADER_LENGTH || u64::from(header_length) > length(patch) {
        return Err(Failure::HeaderLength);
    }
    if u64::from(field(bytes.u32(12))?) != length(patch) {
        return Err(Failure::PatchLength);
    }
    Ok(Header {
        flags: field(bytes.u32(16))?,
        section_count: field(bytes.u32(20))?,
        generation: bytes.u64(24).ok_or(Failure::Truncated)?,
        base_revision: bytes.u64(32).ok_or(Failure::Truncated)?,
        new_revision: bytes.u64(40).ok_or(Failure::Truncated)?,
        length: header_length,
    })
}

#[derive(Clone, Copy, Default)]
struct Section {
    offset: u64,
    length: u64,
}

#[derive(Default)]
struct Sections {
    operations: Section,
    records: Section,
    strings: Section,
    diagnostics: Section,
}

fn sections(patch: &[u8], header: Header) -> Result<Sections, Failure> {
    let bytes = Bytes(patch);
    let table_start = u64::from(header.length);
    let table_end = table_start + u64::from(header.section_count) * u64::from(SECTION_ENTRY_LENGTH);
    if table_end > length(patch) {
        return Err(Failure::SectionTable);
    }
    let mut entries = Vec::new();
    for entry in 0..u64::from(header.section_count) {
        let at = table_start + entry * u64::from(SECTION_ENTRY_LENGTH);
        let read = |offset: u64| bytes.u32(at + offset).ok_or(Failure::SectionTable);
        let kind = read(0)?;
        let section = Section {
            offset: u64::from(read(8)?),
            length: u64::from(read(12)?),
        };
        if section.offset < table_end || section.offset + section.length > length(patch) {
            return Err(Failure::SectionBounds);
        }
        entries.push((kind, section));
    }
    let mut ordered: Vec<Section> = entries
        .iter()
        .map(|entry| entry.1)
        .filter(|section| section.length > 0)
        .collect();
    ordered.sort_by_key(|section| section.offset);
    if ordered
        .windows(2)
        .any(|pair| pair[0].offset + pair[0].length > pair[1].offset)
    {
        return Err(Failure::SectionOverlap);
    }
    let mut found = Sections::default();
    let mut seen = [false; 4];
    for (kind, section) in entries {
        let slot = match kind {
            SECTION_OPERATIONS => &mut found.operations,
            SECTION_RECORDS => &mut found.records,
            SECTION_STRINGS => &mut found.strings,
            SECTION_DIAGNOSTICS => &mut found.diagnostics,
            _ => continue,
        };
        let known = usize::try_from(kind - 1).unwrap_or(0);
        if seen[known] {
            return Err(Failure::DuplicateSection);
        }
        seen[known] = true;
        *slot = section;
    }
    if found.records.length % u64::from(RECORD_LENGTH) != 0 {
        return Err(Failure::Records);
    }
    if found.diagnostics.length % u64::from(DIAGNOSTIC_LENGTH) != 0 {
        return Err(Failure::Diagnostics);
    }
    Ok(found)
}

/// Runs the section and operation checks on a patch whose header passed its checks.
pub fn body(patch: &[u8], header: Header) -> Result<Body, Failure> {
    let found = sections(patch, header)?;
    let bytes = Bytes(patch);
    let diagnostics = (0..found.diagnostics.length / u64::from(DIAGNOSTIC_LENGTH))
        .filter_map(|entry| {
            let at = found.diagnostics.offset + entry * u64::from(DIAGNOSTIC_LENGTH);
            Some(Diagnostic {
                code: bytes.u32(at)?,
                value: bytes.u32(at + 4)?,
                start: bytes.u32(at + 8)?,
                end: bytes.u32(at + 12)?,
            })
        })
        .collect();
    let reader = OperationReader {
        bytes,
        sections: found,
        full_replacement: header.is_full_replacement(),
    };
    Ok(Body {
        operations: reader.operations()?,
        diagnostics,
    })
}

struct OperationReader<'a> {
    bytes: Bytes<'a>,
    sections: Sections,
    full_replacement: bool,
}

impl OperationReader<'_> {
    fn operations(&self) -> Result<Vec<Operation>, Failure> {
        let section = self.sections.operations;
        let end = section.offset + section.length;
        let mut at = section.offset;
        let mut operations = Vec::new();
        let mut follows_plain_text = false;
        while at < end {
            let read_u16 = |offset: u64| {
                (at + offset + 2 <= end)
                    .then(|| self.bytes.u16(at + offset))
                    .flatten()
                    .ok_or(Failure::OperationBounds)
            };
            let opcode = read_u16(0)?;
            let allowed = !self.full_replacement || matches!(opcode, OP_INSERT | OP_PLAIN_TEXT);
            if format::operation_length(opcode, 0).is_none() || !allowed {
                return Err(Failure::Opcode);
            }
            if follows_plain_text {
                return Err(Failure::PlainTextPosition);
            }
            let ancestors = if opcode == OP_REPLACE {
                let count = read_u16(2)?;
                if count == 0 || count > MAX_ANCESTORS {
                    return Err(Failure::AncestorCount);
                }
                count
            } else {
                0
            };
            let operation_length =
                u64::from(format::operation_length(opcode, ancestors).unwrap_or(u32::MAX));
            if at + operation_length > end {
                return Err(Failure::OperationBounds);
            }
            operations.push(self.operation(opcode, at)?);
            follows_plain_text = opcode == OP_PLAIN_TEXT;
            at += operation_length;
        }
        Ok(operations)
    }

    fn operation(&self, opcode: u16, at: u64) -> Result<Operation, Failure> {
        let u32_at = |offset: u64| self.bytes.u32(at + offset).unwrap_or(0);
        let u64_at = |offset: u64| self.bytes.u64(at + offset).unwrap_or(0);
        Ok(match opcode {
            OP_INSERT => {
                let count = u32_at(4);
                if count == 0 {
                    return Err(Failure::RecordReference);
                }
                Operation::Insert {
                    block: u64_at(8),
                    after: u64_at(16),
                    records: self.run(u32_at(24), count, RunShape::Block)?,
                }
            }
            OP_REPLACE => {
                let count = self.bytes.u16(at + 2).unwrap_or(0);
                let ancestors = (0..u64::from(count))
                    .map(|entry| {
                        let base =
                            u64::from(REPLACE_ENTRY_START) + entry * u64::from(ANCESTOR_LENGTH);
                        Ancestor {
                            index: u32_at(base),
                            size: u32_at(base + 4),
                            end: u32_at(base + 8),
                        }
                    })
                    .collect();
                Operation::Replace {
                    block: u64_at(8),
                    start: u32_at(4),
                    removed: u32_at(16),
                    records: self.run(u32_at(24), u32_at(20), RunShape::Subtrees)?,
                    ancestors,
                }
            }
            OP_UPDATE => {
                let kind = self.bytes.u16(at + 2).unwrap_or(0);
                let values = self.bytes.values(at + 20).unwrap_or_default();
                Operation::Update {
                    block: u64_at(8),
                    index: u32_at(4),
                    kind,
                    flags: self.bytes.u16(at + 16).unwrap_or(0),
                    values,
                    strings: self.strings(kind, values)?,
                }
            }
            OP_REMOVE => Operation::Remove { block: u64_at(8) },
            _ => Operation::PlainText { offset: u32_at(4) },
        })
    }

    fn run(&self, first: u32, count: u32, shape: RunShape) -> Result<Vec<Record>, Failure> {
        let available = self.sections.records.length / u64::from(RECORD_LENGTH);
        if count > 0 && u64::from(first) + u64::from(count) > available {
            return Err(Failure::RecordReference);
        }
        let mut records = Vec::new();
        let mut open: Vec<Open> = Vec::new();
        let mut last_top_end: Option<u32> = None;
        for position in 0..count {
            let at = self.sections.records.offset
                + (u64::from(first) + u64::from(position)) * u64::from(RECORD_LENGTH);
            let mut record = self.record(at);
            while open
                .last()
                .is_some_and(|parent| parent.end_index <= position)
            {
                open.pop();
            }
            check_subtree(&record, position, count, shape, open.last())?;
            check_depth(&record, position, shape, open.last(), records.first())?;
            check_range(&record, open.last_mut(), &mut last_top_end)?;
            record.strings = self.strings(record.kind, record.values)?;
            open.push(Open {
                end_index: position + record.size,
                depth: u32::from(record.depth),
                start: record.start,
                end: record.end,
                last_child_end: record.start,
            });
            records.push(record);
        }
        Ok(records)
    }

    fn record(&self, at: u64) -> Record {
        Record {
            kind: self.bytes.u16(at).unwrap_or(0),
            flags: self.bytes.u16(at + 2).unwrap_or(0),
            depth: self.bytes.u16(at + 4).unwrap_or(0),
            size: self.bytes.u32(at + 8).unwrap_or(0),
            start: self.bytes.u32(at + 12).unwrap_or(0),
            end: self.bytes.u32(at + 16).unwrap_or(0),
            values: self.bytes.values(at + 20).unwrap_or_default(),
            strings: Vec::new(),
        }
    }

    fn strings(&self, kind: u16, values: [u32; 4]) -> Result<Vec<String>, Failure> {
        let pool = self.sections.strings;
        let texts = (0..format::reference_count(kind))
            .map(|reference| {
                let offset = u64::from(values[reference * 2]);
                let length = u64::from(values[reference * 2 + 1]);
                if offset + length > pool.length {
                    return Err(Failure::StringReference);
                }
                let start =
                    usize::try_from(pool.offset + offset).map_err(|_| Failure::StringReference)?;
                let end = usize::try_from(pool.offset + offset + length)
                    .map_err(|_| Failure::StringReference)?;
                self.bytes.0.get(start..end).ok_or(Failure::StringReference)
            })
            .collect::<Result<Vec<_>, _>>()?;
        texts
            .into_iter()
            .map(|text| String::from_utf8(text.to_vec()).map_err(|_| Failure::Utf8))
            .collect()
    }
}

const REPLACE_ENTRY_START: u32 = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunShape {
    Block,
    Subtrees,
}

struct Open {
    end_index: u32,
    depth: u32,
    start: u32,
    end: u32,
    last_child_end: u32,
}

fn check_subtree(
    record: &Record,
    position: u32,
    count: u32,
    shape: RunShape,
    parent: Option<&Open>,
) -> Result<(), Failure> {
    let end_index = u64::from(position) + u64::from(record.size);
    let limit = parent.map_or(u64::from(count), |parent| u64::from(parent.end_index));
    let covers_block = shape == RunShape::Subtrees || position > 0 || record.size == count;
    if record.size == 0
        || end_index > limit
        || (format::is_segment(record.kind) && record.size != 1)
        || !covers_block
    {
        return Err(Failure::Subtree);
    }
    Ok(())
}

fn check_depth(
    record: &Record,
    position: u32,
    shape: RunShape,
    parent: Option<&Open>,
    first: Option<&Record>,
) -> Result<(), Failure> {
    let expected = match (parent, shape, first) {
        (Some(parent), _, _) => parent.depth + 1,
        (None, RunShape::Block, _) => 0,
        (None, RunShape::Subtrees, Some(first)) if position > 0 => u32::from(first.depth),
        (None, RunShape::Subtrees, _) => u32::from(record.depth),
    };
    if u32::from(record.depth) != expected {
        return Err(Failure::Depth);
    }
    Ok(())
}

fn check_range(
    record: &Record,
    parent: Option<&mut Open>,
    last_top_end: &mut Option<u32>,
) -> Result<(), Failure> {
    if record.start > record.end {
        return Err(Failure::Range);
    }
    if let Some(parent) = parent {
        if record.start < parent.start
            || record.end > parent.end
            || record.start < parent.last_child_end
        {
            return Err(Failure::Range);
        }
        parent.last_child_end = record.end;
    } else {
        if last_top_end.is_some_and(|end| record.start < end) {
            return Err(Failure::Range);
        }
        *last_top_end = Some(record.end);
    }
    Ok(())
}
