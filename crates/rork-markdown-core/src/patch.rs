use std::collections::HashMap;

use crate::document::{Record, Strings};

const MAGIC: [u8; 4] = *b"RMDP";
const MAJOR_VERSION: u16 = 1;
const MINOR_VERSION: u16 = 0;
const HEADER_LENGTH: usize = 48;
const SECTION_ENTRY_LENGTH: usize = 16;
const RECORD_LENGTH: usize = 36;

pub const FLAG_FULL_REPLACEMENT: u32 = 1;
pub const FLAG_REPLACED_INPUT: u32 = 1 << 1;

const SECTION_OPERATIONS: u32 = 1;
const SECTION_RECORDS: u32 = 2;
const SECTION_STRINGS: u32 = 3;
const SECTION_DIAGNOSTICS: u32 = 4;

const OP_INSERT: u16 = 1;
const OP_REPLACE: u16 = 2;
const OP_UPDATE: u16 = 3;
const OP_REMOVE: u16 = 4;
const OP_PLAIN_TEXT: u16 = 5;

pub const DIAGNOSTIC_REPLACED_INPUT: u32 = 1;

/// The fields of one ancestor entry of a Replace.
#[derive(Clone, Copy, Debug)]
pub struct Ancestor {
    pub index: usize,
    pub size: usize,
    pub end: u32,
}

/// The revisions and flags that a patch's header carries.
#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub flags: u32,
    pub generation: u64,
    pub base_revision: u64,
    pub new_revision: u64,
}

/// Collects the sections of one patch and writes them out with a header.
///
/// Each string goes into the pool once per patch, at the place where the first record that
/// references it is written.
pub struct Encoder<'a> {
    strings: &'a Strings,
    operations: Vec<u8>,
    records: Vec<u8>,
    pool: Vec<u8>,
    pooled: HashMap<u32, [u32; 2]>,
    diagnostics: Vec<u8>,
}

impl<'a> Encoder<'a> {
    pub fn new(strings: &'a Strings) -> Self {
        Self {
            strings,
            operations: Vec::new(),
            records: Vec::new(),
            pool: Vec::new(),
            pooled: HashMap::new(),
            diagnostics: Vec::new(),
        }
    }

    pub fn has_operations(&self) -> bool {
        !self.operations.is_empty()
    }

    pub fn insert(&mut self, block: u64, after: u64, records: &[Record]) {
        let first = self.records(records);
        self.operations.reserve(32);
        self.u16(OP_INSERT);
        self.u16(0);
        self.u32(count(records.len()));
        self.u64(block);
        self.u64(after);
        self.u32(first);
        self.u32(0);
    }

    pub fn replace(
        &mut self,
        block: u64,
        start: usize,
        removed: usize,
        records: &[Record],
        ancestors: &[Ancestor],
    ) {
        let first = if records.is_empty() {
            0
        } else {
            self.records(records)
        };
        self.operations.reserve(32 + 12 * ancestors.len());
        self.u16(OP_REPLACE);
        self.u16(u16::try_from(ancestors.len()).unwrap_or(u16::MAX));
        self.u32(count(start));
        self.u64(block);
        self.u32(count(removed));
        self.u32(count(records.len()));
        self.u32(first);
        self.u32(0);
        for ancestor in ancestors {
            self.u32(count(ancestor.index));
            self.u32(count(ancestor.size));
            self.u32(ancestor.end);
        }
    }

    pub fn update(&mut self, block: u64, index: usize, record: &Record) {
        let values = self.values(record);
        self.operations.reserve(40);
        self.u16(OP_UPDATE);
        self.u16(u16::from(record.kind));
        self.u32(count(index));
        self.u64(block);
        self.u16(record.flags);
        self.u16(0);
        for value in values {
            self.u32(value);
        }
        self.u32(0);
    }

    pub fn remove(&mut self, block: u64) {
        self.operations.reserve(16);
        self.u16(OP_REMOVE);
        self.u16(0);
        self.u32(0);
        self.u64(block);
    }

    pub fn plain_text(&mut self, offset: u32) {
        self.operations.reserve(8);
        self.u16(OP_PLAIN_TEXT);
        self.u16(0);
        self.u32(offset);
    }

    pub fn diagnostic(&mut self, code: u32, value: u32, start: u32, end: u32) {
        for field in [code, value, start, end] {
            self.diagnostics.extend_from_slice(&field.to_le_bytes());
        }
    }

    /// Returns the patch, with each section that is not empty in the order operations, records,
    /// string pool and diagnostics.
    pub fn finish(self, header: Header) -> Vec<u8> {
        let sections = [
            (SECTION_OPERATIONS, self.operations.as_slice()),
            (SECTION_RECORDS, self.records.as_slice()),
            (SECTION_STRINGS, self.pool.as_slice()),
            (SECTION_DIAGNOSTICS, self.diagnostics.as_slice()),
        ]
        .into_iter()
        .filter(|(_, bytes)| !bytes.is_empty());
        let section_count = sections.clone().count();
        let table_length = section_count * SECTION_ENTRY_LENGTH;
        let body_length: usize = sections.clone().map(|(_, bytes)| bytes.len()).sum();
        let length = HEADER_LENGTH + table_length + body_length;
        let mut patch = Vec::with_capacity(length);
        patch.extend_from_slice(&MAGIC);
        patch.extend_from_slice(&MAJOR_VERSION.to_le_bytes());
        patch.extend_from_slice(&MINOR_VERSION.to_le_bytes());
        patch.extend_from_slice(&count(HEADER_LENGTH).to_le_bytes());
        patch.extend_from_slice(&count(length).to_le_bytes());
        patch.extend_from_slice(&header.flags.to_le_bytes());
        patch.extend_from_slice(&count(section_count).to_le_bytes());
        patch.extend_from_slice(&header.generation.to_le_bytes());
        patch.extend_from_slice(&header.base_revision.to_le_bytes());
        patch.extend_from_slice(&header.new_revision.to_le_bytes());
        let mut offset = HEADER_LENGTH + table_length;
        for (kind, bytes) in sections.clone() {
            for field in [kind, 0, count(offset), count(bytes.len())] {
                patch.extend_from_slice(&field.to_le_bytes());
            }
            offset += bytes.len();
        }
        for (_, bytes) in sections {
            patch.extend_from_slice(bytes);
        }
        patch
    }

    /// Adds records to the records section and returns the index of the first.
    fn records(&mut self, records: &[Record]) -> u32 {
        let first = count(self.records.len() / RECORD_LENGTH);
        self.records.reserve(records.len() * RECORD_LENGTH);
        for record in records {
            let values = self.values(record);
            let mut bytes = [0; RECORD_LENGTH];
            let halves = [u16::from(record.kind), record.flags, record.depth, 0];
            let words = [record.size, record.start, record.end]
                .into_iter()
                .chain(values);
            let (fields, rest) = bytes.split_at_mut(8);
            for (slot, half) in fields.as_chunks_mut::<2>().0.iter_mut().zip(halves) {
                *slot = half.to_le_bytes();
            }
            for (slot, word) in rest.as_chunks_mut::<4>().0.iter_mut().zip(words) {
                *slot = word.to_le_bytes();
            }
            self.records.extend_from_slice(&bytes);
        }
        first
    }

    /// Returns the values that a record carries in a patch, with each string id turned into an
    /// offset and a length in the pool.
    fn values(&mut self, record: &Record) -> [u32; 4] {
        match record.kind.string_count() {
            0 => record.values,
            references => {
                let mut values = record.values;
                for index in 0..references {
                    let [offset, length] = self.pool(record.values[index]);
                    values[2 * index] = offset;
                    values[2 * index + 1] = length;
                }
                values
            }
        }
    }

    fn pool(&mut self, id: u32) -> [u32; 2] {
        if let Some(&reference) = self.pooled.get(&id) {
            return reference;
        }
        let text = self.strings.get(id).unwrap_or_default();
        let reference = [count(self.pool.len()), count(text.len())];
        self.pool.extend_from_slice(text.as_bytes());
        self.pooled.insert(id, reference);
        reference
    }

    fn u16(&mut self, value: u16) {
        self.operations.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.operations.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.operations.extend_from_slice(&value.to_le_bytes());
    }
}

/// Converts a count or an index into the 32-bit field that a patch stores it in.
///
/// A patch stores its own length in 32 bits too, so a value that does not fit could never be sent,
/// and the conversion saturates instead of failing.
pub fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
