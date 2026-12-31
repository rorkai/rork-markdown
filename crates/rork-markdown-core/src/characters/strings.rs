//! A map from strings to strings that takes little room in the library.

use std::cmp::Ordering;

/// The entries of a sorted table of strings, one after another in a single run of bytes.
///
/// Each string of the table itself needs an address and a length, which take 16 bytes on a device of
/// 64 bits, and the loader has to correct every address. With thousands of short strings that takes
/// more room than their text.
pub(super) struct StringMap<const ENTRIES: usize, const BYTES: usize> {
    /// The offset of each entry in `bytes`, in the order of the keys.
    starts: [u16; ENTRIES],
    /// The length of the key, the length of the value, the key and the value of each entry.
    bytes: [u8; BYTES],
}

/// Returns how many bytes the entries of a [`StringMap`] take.
pub(super) const fn byte_count(table: &[(&str, &str)]) -> usize {
    let mut count = 0;
    let mut index = 0;
    while index < table.len() {
        let (key, value) = table[index];
        count += 2 + key.len() + value.len();
        index += 1;
    }
    count
}

impl<const ENTRIES: usize, const BYTES: usize> StringMap<ENTRIES, BYTES> {
    /// Packs a table whose keys are in byte order, while the compiler runs.
    ///
    /// # Panics
    ///
    /// The build fails for a string of more than 255 bytes and for a table that offsets of 16 bits
    /// cannot cover.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "The assertions check what the casts need."
    )]
    pub(super) const fn new(table: &[(&str, &str); ENTRIES]) -> Self {
        assert!(
            BYTES <= u16::MAX as usize,
            "The table needs longer offsets."
        );
        let mut starts = [0; ENTRIES];
        let mut bytes = [0; BYTES];
        let mut end = 0;
        let mut index = 0;
        while index < ENTRIES {
            let (key, value) = table[index];
            assert!(
                key.len() <= 255 && value.len() <= 255,
                "A string is too long."
            );
            starts[index] = end as u16;
            bytes[end] = key.len() as u8;
            bytes[end + 1] = value.len() as u8;
            let (_, rest) = bytes.split_at_mut(end + 2);
            let (key_bytes, rest) = rest.split_at_mut(key.len());
            key_bytes.copy_from_slice(key.as_bytes());
            rest.split_at_mut(value.len())
                .0
                .copy_from_slice(value.as_bytes());
            end += 2 + key.len() + value.len();
            index += 1;
        }
        Self { starts, bytes }
    }

    /// Returns the value of a key, or `None` when the table does not have it.
    pub(super) fn get(&self, key: &str) -> Option<&str> {
        let compare = |start: &u16| {
            self.entry(*start)
                .map_or(Ordering::Greater, |(candidate, _)| {
                    candidate.cmp(key.as_bytes())
                })
        };
        let index = self.starts.binary_search_by(compare).ok()?;
        let (_, value) = self.entry(*self.starts.get(index)?)?;
        str::from_utf8(value).ok()
    }

    fn entry(&self, start: u16) -> Option<(&[u8], &[u8])> {
        let [key, value, strings @ ..] = self.bytes.get(usize::from(start)..)? else {
            return None;
        };
        let (key, rest) = strings.split_at_checked(usize::from(*key))?;
        Some((key, rest.get(..usize::from(*value))?))
    }
}
