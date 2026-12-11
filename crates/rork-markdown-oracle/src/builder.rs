use crate::format::{
    FLAG_FULL_REPLACEMENT, HEADER_LENGTH, MAGIC, MAJOR_VERSION, MINOR_VERSION, OP_INSERT,
    OP_PLAIN_TEXT, OP_REMOVE, OP_REPLACE, OP_UPDATE, SECTION_DIAGNOSTICS, SECTION_ENTRY_LENGTH,
    SECTION_OPERATIONS, SECTION_RECORDS, SECTION_STRINGS,
};

/// A record that the builder writes as it is, valid or not.
#[derive(Clone, Copy, Debug)]
pub struct Rec {
    pub kind: u16,
    pub flags: u16,
    pub depth: u16,
    pub size: u32,
    pub start: u32,
    pub end: u32,
    pub values: [u32; 4],
}

pub fn rec(kind: u16, depth: u16, size: u32, start: u32, end: u32) -> Rec {
    Rec {
        kind,
        flags: 0,
        depth,
        size,
        start,
        end,
        values: [0; 4],
    }
}

impl Rec {
    pub fn flags(self, flags: u16) -> Self {
        Self { flags, ..self }
    }

    pub fn values(self, values: [u32; 4]) -> Self {
        Self { values, ..self }
    }
}

fn length(bytes: &[u8]) -> u32 {
    u32::try_from(bytes.len()).unwrap_or(u32::MAX)
}

/// Writes a patch field by field without checking anything, so that a fixture can describe a
/// malformed patch as easily as a valid one.
pub struct PatchBuilder {
    pub minor: u16,
    pub flags: u32,
    pub generation: u64,
    pub base_revision: u64,
    pub new_revision: u64,
    operations: Vec<u8>,
    records: Vec<u8>,
    strings: Vec<u8>,
    diagnostics: Vec<u8>,
    extra_sections: Vec<(u32, Vec<u8>)>,
}

impl PatchBuilder {
    pub fn new(generation: u64, base_revision: u64, new_revision: u64) -> Self {
        Self {
            minor: MINOR_VERSION,
            flags: 0,
            generation,
            base_revision,
            new_revision,
            operations: Vec::new(),
            records: Vec::new(),
            strings: Vec::new(),
            diagnostics: Vec::new(),
            extra_sections: Vec::new(),
        }
    }

    pub fn snapshot(generation: u64, revision: u64) -> Self {
        let mut builder = Self::new(generation, revision, revision);
        builder.flags = FLAG_FULL_REPLACEMENT;
        builder
    }

    /// Adds text to the string pool and returns its offset and length.
    pub fn string(&mut self, text: &str) -> [u32; 2] {
        self.raw_string(text.as_bytes())
    }

    pub fn raw_string(&mut self, bytes: &[u8]) -> [u32; 2] {
        let offset = length(&self.strings);
        self.strings.extend_from_slice(bytes);
        [offset, length(bytes)]
    }

    /// Adds records to the records section and returns the index of the first.
    pub fn records(&mut self, records: &[Rec]) -> u32 {
        let first = length(&self.records) / 36;
        for record in records {
            self.records.extend_from_slice(&record.kind.to_le_bytes());
            self.records.extend_from_slice(&record.flags.to_le_bytes());
            self.records.extend_from_slice(&record.depth.to_le_bytes());
            self.records.extend_from_slice(&0_u16.to_le_bytes());
            self.records.extend_from_slice(&record.size.to_le_bytes());
            self.records.extend_from_slice(&record.start.to_le_bytes());
            self.records.extend_from_slice(&record.end.to_le_bytes());
            for value in record.values {
                self.records.extend_from_slice(&value.to_le_bytes());
            }
        }
        first
    }

    pub fn insert(&mut self, block: u64, after: u64, records: &[Rec]) -> &mut Self {
        let first = self.records(records);
        self.insert_raw(block, after, first, length_of(records))
    }

    pub fn insert_raw(&mut self, block: u64, after: u64, first: u32, count: u32) -> &mut Self {
        self.u16(OP_INSERT)
            .u16(0)
            .u32(count)
            .u64(block)
            .u64(after)
            .u32(first)
            .u32(0)
    }

    pub fn replace(
        &mut self,
        block: u64,
        start: u32,
        removed: u32,
        records: &[Rec],
        ancestors: &[[u32; 3]],
    ) -> &mut Self {
        let first = self.records(records);
        let count = u16::try_from(ancestors.len()).unwrap_or(u16::MAX);
        self.u16(OP_REPLACE)
            .u16(count)
            .u32(start)
            .u64(block)
            .u32(removed)
            .u32(length_of(records))
            .u32(first)
            .u32(0);
        for [index, size, end] in ancestors {
            self.u32(*index).u32(*size).u32(*end);
        }
        self
    }

    pub fn update(&mut self, block: u64, index: u32, record: Rec) -> &mut Self {
        self.u16(OP_UPDATE).u16(record.kind).u32(index).u64(block);
        self.u16(record.flags).u16(0);
        for value in record.values {
            self.u32(value);
        }
        self.u32(0)
    }

    pub fn remove(&mut self, block: u64) -> &mut Self {
        self.u16(OP_REMOVE).u16(0).u32(0).u64(block)
    }

    pub fn plain_text(&mut self, offset: u32) -> &mut Self {
        self.u16(OP_PLAIN_TEXT).u16(0).u32(offset)
    }

    pub fn diagnostic(&mut self, code: u32, value: u32, start: u32, end: u32) -> &mut Self {
        for field in [code, value, start, end] {
            self.diagnostics.extend_from_slice(&field.to_le_bytes());
        }
        self
    }

    /// Adds a section of any kind after the known ones.
    pub fn section(&mut self, kind: u32, bytes: &[u8]) -> &mut Self {
        self.extra_sections.push((kind, bytes.to_vec()));
        self
    }

    pub fn u16(&mut self, value: u16) -> &mut Self {
        self.operations.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn u32(&mut self, value: u32) -> &mut Self {
        self.operations.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn u64(&mut self, value: u64) -> &mut Self {
        self.operations.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// Returns the patch, with each non-empty section in the order operations, records, string
    /// pool, diagnostics and then the extra sections.
    pub fn build(&self) -> Vec<u8> {
        let mut sections: Vec<(u32, &[u8])> = [
            (SECTION_OPERATIONS, self.operations.as_slice()),
            (SECTION_RECORDS, self.records.as_slice()),
            (SECTION_STRINGS, self.strings.as_slice()),
            (SECTION_DIAGNOSTICS, self.diagnostics.as_slice()),
        ]
        .into_iter()
        .filter(|section| !section.1.is_empty())
        .collect();
        sections.extend(
            self.extra_sections
                .iter()
                .map(|(kind, bytes)| (*kind, bytes.as_slice())),
        );
        let count = u32::try_from(sections.len()).unwrap_or(u32::MAX);
        let mut offset = HEADER_LENGTH + count * SECTION_ENTRY_LENGTH;
        let mut table = Vec::new();
        let mut body = Vec::new();
        for (kind, bytes) in &sections {
            for field in [*kind, 0, offset, length(bytes)] {
                table.extend_from_slice(&field.to_le_bytes());
            }
            body.extend_from_slice(bytes);
            offset += length(bytes);
        }
        let mut patch = Vec::new();
        patch.extend_from_slice(&MAGIC);
        patch.extend_from_slice(&MAJOR_VERSION.to_le_bytes());
        patch.extend_from_slice(&self.minor.to_le_bytes());
        patch.extend_from_slice(&HEADER_LENGTH.to_le_bytes());
        patch.extend_from_slice(&offset.to_le_bytes());
        patch.extend_from_slice(&self.flags.to_le_bytes());
        patch.extend_from_slice(&count.to_le_bytes());
        patch.extend_from_slice(&self.generation.to_le_bytes());
        patch.extend_from_slice(&self.base_revision.to_le_bytes());
        patch.extend_from_slice(&self.new_revision.to_le_bytes());
        patch.extend_from_slice(&table);
        patch.extend_from_slice(&body);
        patch
    }
}

fn length_of(records: &[Rec]) -> u32 {
    u32::try_from(records.len()).unwrap_or(u32::MAX)
}

/// Overwrites bytes of a built patch, for a fixture that breaks one field.
pub fn overwrite(mut patch: Vec<u8>, offset: usize, bytes: &[u8]) -> Vec<u8> {
    if let Some(target) = patch.get_mut(offset..offset + bytes.len()) {
        target.copy_from_slice(bytes);
    }
    patch
}
